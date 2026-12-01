//! Wait-free sequence-tracked `ArcSlot<T>` and sub-frame `EyeFillInterpolator` (Ticket #60).

use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use wf_proto::FastPose;

/// Sequence-tracked `Arc<T>` slot sharing immutable snapshots across runtime loops
/// with `O(1)` atomic sequence checks and zero deep geometry clones.
pub struct ArcSlot<T> {
    seq: AtomicU64,
    inner: RwLock<Arc<T>>,
}

impl<T: Default> Default for ArcSlot<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> ArcSlot<T> {
    pub fn new(initial: T) -> Self {
        Self::from_arc(Arc::new(initial))
    }

    pub fn from_arc(initial: Arc<T>) -> Self {
        Self {
            seq: AtomicU64::new(0),
            inner: RwLock::new(initial),
        }
    }

    /// Publishes a new value by wrapping it in `Arc` before swapping the pointer under a brief guard.
    pub fn store(&self, val: T) -> u64 {
        self.store_arc(Arc::new(val))
    }

    /// Publishes a pre-built `Arc<T>` with zero allocation and bumps the monotonic sequence number.
    pub fn store_arc(&self, arc: Arc<T>) -> u64 {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        *guard = arc;
        let next = self.seq.fetch_add(1, Ordering::Release) + 1;
        drop(guard);
        next
    }

    pub fn load(&self) -> Arc<T> {
        Arc::clone(&self.inner.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn load_with_seq(&self) -> (u64, Arc<T>) {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let s = self.seq.load(Ordering::Acquire);
        (s, Arc::clone(&guard))
    }

    /// Wait-free fast path when unchanged (`0` lock acquisitions if `seq == *last_seq`).
    pub fn load_if_newer(&self, last_seq: &mut u64) -> Option<Arc<T>> {
        let current = self.seq.load(Ordering::Acquire);
        if current == *last_seq {
            return None;
        }
        let (s, arc) = self.load_with_seq();
        *last_seq = s;
        Some(arc)
    }

    #[inline]
    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }
}

#[inline]
fn wrap_pi(rad: f32) -> f32 {
    (rad + PI).rem_euclid(TAU) - PI
}

fn poses_distinct(a: &FastPose, b: &FastPose) -> bool {
    if a.avatar_addr != b.avatar_addr {
        return true;
    }
    for i in 0..3 {
        if (a.player_pos[i] - b.player_pos[i]).abs() > 1e-5 {
            return true;
        }
    }
    for i in 0..16 {
        if (a.camera_matrix[i] - b.camera_matrix[i]).abs() > 1e-5 {
            return true;
        }
    }
    false
}

/// Smoothly interpolates / dead-reckons intermediate `500 Hz` / `250 Hz` camera & player poses
/// between coarser game render frames (`60–144 Hz`), clamped to one render interval.
#[derive(Clone, Debug)]
pub struct EyeFillInterpolator {
    curr: Option<FastPose>,
    vel: [f32; 3],
    yaw_rate: f32,
    pitch_rate: f32,
    frame_dt_ms: f32,
    out_seq: u64,
}

impl Default for EyeFillInterpolator {
    fn default() -> Self {
        Self {
            curr: None,
            vel: [0.0; 3],
            yaw_rate: 0.0,
            pitch_rate: 0.0,
            frame_dt_ms: 16.0,
            out_seq: 0,
        }
    }
}

impl EyeFillInterpolator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Interpolates between two poses `a` and `b` (`alpha` in `[0.0, 1.0]`) using shortest-angle yaw.
    pub fn interpolate(a: &FastPose, b: &FastPose, alpha: f32) -> FastPose {
        let t = alpha.clamp(0.0, 1.0);
        if t <= 0.0 {
            return *a;
        }
        if t >= 1.0 {
            return *b;
        }
        let (ya, pa) = wf_replay::yaw_pitch_from_matrix(&a.camera_matrix);
        let (yb, pb) = wf_replay::yaw_pitch_from_matrix(&b.camera_matrix);
        let yaw = wrap_pi(ya + wrap_pi(yb - ya) * t);
        let pitch = (pa + (pb - pa) * t).clamp(-1.45, 1.45);
        let rot = wf_autopilot::matrix_from_yaw_pitch(yaw, pitch);

        let mut m = [0.0f32; 16];
        for i in 0..16 {
            m[i] = a.camera_matrix[i] + (b.camera_matrix[i] - a.camera_matrix[i]) * t;
        }
        for idx in [0usize, 3, 5, 7, 8, 11] {
            m[idx] = rot[idx];
        }

        FastPose {
            seq: if t < 0.5 { a.seq } else { b.seq },
            timestamp_ms: a.timestamp_ms
                + ((b.timestamp_ms.saturating_sub(a.timestamp_ms) as f32) * t).round() as u64,
            camera_matrix: m,
            player_pos: [
                a.player_pos[0] + (b.player_pos[0] - a.player_pos[0]) * t,
                a.player_pos[1] + (b.player_pos[1] - a.player_pos[1]) * t,
                a.player_pos[2] + (b.player_pos[2] - a.player_pos[2]) * t,
            ],
            avatar_addr: b.avatar_addr,
            in_operator: b.in_operator,
            in_archwing: b.in_archwing,
            in_vehicle: b.in_vehicle,
            hp: a.hp + (b.hp - a.hp) * t,
            shield: a.shield + (b.shield - a.shield) * t,
            energy: a.energy + (b.energy - a.energy) * t,
        }
    }

    /// Observes a raw pose read from game memory; ignores duplicate sub-frame reads when computing velocity.
    pub fn observe_raw(&mut self, raw: FastPose) {
        let Some(prev) = self.curr.as_mut() else {
            self.curr = Some(raw);
            return;
        };
        if !poses_distinct(prev, &raw) {
            prev.hp = raw.hp;
            prev.shield = raw.shield;
            prev.energy = raw.energy;
            prev.in_operator = raw.in_operator;
            prev.in_archwing = raw.in_archwing;
            prev.in_vehicle = raw.in_vehicle;
            return;
        }
        let dt_ms = (raw.timestamp_ms.saturating_sub(prev.timestamp_ms) as f32).clamp(2.0, 100.0);
        let dx = raw.player_pos[0] - prev.player_pos[0];
        let dy = raw.player_pos[1] - prev.player_pos[1];
        let dz = raw.player_pos[2] - prev.player_pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > 8.0 || prev.avatar_addr != raw.avatar_addr {
            self.vel = [0.0; 3];
            self.yaw_rate = 0.0;
            self.pitch_rate = 0.0;
        } else {
            let inv_dt = 1000.0 / dt_ms;
            self.vel = [dx * inv_dt, dy * inv_dt, dz * inv_dt];
            let (y0, p0) = wf_replay::yaw_pitch_from_matrix(&prev.camera_matrix);
            let (y1, p1) = wf_replay::yaw_pitch_from_matrix(&raw.camera_matrix);
            self.yaw_rate = wrap_pi(y1 - y0) * inv_dt;
            self.pitch_rate = (p1 - p0) * inv_dt;
            self.frame_dt_ms = dt_ms.clamp(4.0, 24.0);
        }
        self.curr = Some(raw);
    }

    /// Samples a smoothly filled pose at `now_ms`, advancing at most one render frame interval.
    pub fn sample(&self, now_ms: u64) -> Option<FastPose> {
        let base = self.curr?;
        let ahead_ms = (now_ms.saturating_sub(base.timestamp_ms) as f32).min(self.frame_dt_ms);
        if ahead_ms <= 1e-3 {
            return Some(base);
        }
        let dt_s = ahead_ms * 0.001;
        let (y0, p0) = wf_replay::yaw_pitch_from_matrix(&base.camera_matrix);
        let yaw = wrap_pi(y0 + self.yaw_rate * dt_s);
        let pitch = (p0 + self.pitch_rate * dt_s).clamp(-1.45, 1.45);
        let rot = wf_autopilot::matrix_from_yaw_pitch(yaw, pitch);
        let mut m = base.camera_matrix;
        for idx in [0usize, 3, 5, 7, 8, 11] {
            m[idx] = rot[idx];
        }
        Some(FastPose {
            seq: base.seq.saturating_add(1),
            timestamp_ms: now_ms.max(base.timestamp_ms),
            camera_matrix: m,
            player_pos: [
                base.player_pos[0] + self.vel[0] * dt_s,
                base.player_pos[1] + self.vel[1] * dt_s,
                base.player_pos[2] + self.vel[2] * dt_s,
            ],
            ..base
        })
    }

    /// Convenience helper combining `observe_raw` + monotonic `seq` assignment at `now_ms`.
    pub fn push_and_sample(&mut self, raw: FastPose, now_ms: u64) -> FastPose {
        self.observe_raw(raw);
        let mut out = self.sample(now_ms).unwrap_or(raw);
        self.out_seq = self.out_seq.wrapping_add(1);
        out.seq = self.out_seq;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_slot_tracks_sequence_and_shares_arc_without_deep_clone() {
        let slot = ArcSlot::new(vec![1u32, 2, 3]);
        assert_eq!(slot.seq(), 0);
        let mut seen_seq = 0u64;
        assert!(slot.load_if_newer(&mut seen_seq).is_none());

        let payload = Arc::new(vec![10u32, 20, 30, 40]);
        let raw_ptr = payload.as_ptr();
        let s1 = slot.store_arc(Arc::clone(&payload));
        assert_eq!(s1, 1);

        let got = slot.load_if_newer(&mut seen_seq).expect("newer snapshot");
        assert_eq!(seen_seq, 1);
        assert_eq!(
            got.as_ptr(),
            raw_ptr,
            "must share exact allocation with 0 deep clone"
        );
        assert!(slot.load_if_newer(&mut seen_seq).is_none());
    }

    #[test]
    fn eye_fill_interpolator_wraps_shortest_yaw_and_fills_inter_frame_ticks() {
        let mut a = FastPose::default();
        a.timestamp_ms = 1000;
        a.player_pos = [0.0, 1.0, 0.0];
        a.camera_matrix = wf_autopilot::matrix_from_yaw_pitch(3.04, 0.0); // ~+174 deg

        let mut b = a;
        b.timestamp_ms = 1016;
        b.player_pos = [0.16, 1.0, 0.0];
        b.camera_matrix = wf_autopilot::matrix_from_yaw_pitch(-3.04, 0.2); // ~-174 deg (across +/-pi)

        let mid = EyeFillInterpolator::interpolate(&a, &b, 0.5);
        assert!((mid.player_pos[0] - 0.08).abs() < 1e-4);
        let (mid_yaw, mid_pitch) = wf_replay::yaw_pitch_from_matrix(&mid.camera_matrix);
        assert!(
            mid_yaw.abs() > 3.0,
            "shortest-angle interpolation across +/-pi must stay near pi, got {mid_yaw}"
        );
        assert!((mid_pitch - 0.1).abs() < 1e-2);

        let mut interp = EyeFillInterpolator::new();
        interp.observe_raw(a);
        // Duplicate memory poll before render frame updates must not zero velocity later.
        let mut dup = a;
        dup.timestamp_ms = 1002;
        interp.observe_raw(dup);
        interp.observe_raw(b); // 16 ms render step: +10 m/s along X

        let sub = interp.sample(1024).expect("sampled sub-frame pose"); // +8 ms (half frame ahead)
        assert!(
            sub.player_pos[0] > 0.22 && sub.player_pos[0] < 0.26,
            "expected ~0.24 m at +8 ms, got {}",
            sub.player_pos[0]
        );
        // Clamped if game freezes for 500 ms (must not extrapolate unboundedly).
        let frozen = interp.sample(1500).expect("clamped pose");
        assert!(frozen.player_pos[0] <= 0.40);
    }
}

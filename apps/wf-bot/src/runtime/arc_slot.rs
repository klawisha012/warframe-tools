//! Wait-free sequence-tracked `ArcSlot<T>` for sharing immutable snapshots across threads.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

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
}

//! Priority RAM tile-baking background `Runtime Worker` for `Indoor NavMesh` (ADR-0024, Spec #126).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use wf_spatial::navmesh::TileCoord;
use wf_spatial::physx::Geometry;

use super::ArcSlot;

/// Priority window around `(player, goal)` baked before draining the rest of the mission into RAM.
pub const PRIORITY_RADIUS_M: f32 = 64.0;
/// Immediate player-neighborhood radius baked in parallel as Stage 1 (`< 30 ms` target).
pub const IMMEDIATE_PRIORITY_RADIUS_M: f32 = 40.0;

/// Contract 6 (`Spec #126`): background tile baker seam owned by `wf_spatial` integration wiring.
pub trait TileBakeDriver: Send + 'static {
    type Snapshot: Send + Sync + 'static;

    fn tile_grid(&self, geom: &Geometry) -> Vec<TileCoord>;

    fn bake_and_mount(
        &mut self,
        geom: &Geometry,
        coord: TileCoord,
    ) -> Option<Arc<Self::Snapshot>>;

    /// When `true`, [`NavMeshWorker`] drives staged multi-core parallel batches
    /// (Stage 1 immediate player radius `< 30 ms`, Stage 2 remaining base tiles, Stage 3 Pass-2
    /// parkour links `< 400 ms` total) instead of sequential per-tile baking.
    fn supports_parallel_batch(&self) -> bool {
        false
    }

    /// Pass-1 parallel base-tile bake & mount for a batch of tile coordinates.
    fn bake_batch_base(
        &mut self,
        _geom: &Geometry,
        _coords: &[TileCoord],
    ) -> Option<Arc<Self::Snapshot>> {
        None
    }

    /// Pass-2 parallel off-mesh parkour link attachment for tiles mounted since `reset_world`.
    fn finalize_batch_links(&mut self, _geom: &Geometry) -> Option<Arc<Self::Snapshot>> {
        None
    }

    fn reset_world(&mut self);
}

#[derive(Clone, Copy, Debug)]
struct Focus {
    player: [f32; 3],
    goal: Option<[f32; 3]>,
}

struct WorldInput {
    geom: Arc<Geometry>,
    origin: [f32; 3],
    tile_size_m: f32,
    gen: u64,
}

struct SharedState {
    world: Option<WorldInput>,
    focus: Option<Focus>,
}

/// Background worker that priority-bakes `Indoor NavMesh` tiles into RAM and publishes snapshots
/// via wait-free `ArcSlot`.
pub struct NavMeshWorker<D: TileBakeDriver> {
    slot: Arc<ArcSlot<Option<Arc<D::Snapshot>>>>,
    state: Arc<(Mutex<SharedState>, Condvar)>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl<D: TileBakeDriver> NavMeshWorker<D> {
    pub fn spawn(mut driver: D) -> Self {
        let slot = Arc::new(ArcSlot::new(None));
        let state = Arc::new((
            Mutex::new(SharedState {
                world: None,
                focus: None,
            }),
            Condvar::new(),
        ));
        let stop = Arc::new(AtomicBool::new(false));

        let slot_bg = Arc::clone(&slot);
        let state_bg = Arc::clone(&state);
        let stop_bg = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .name("wf-navmesh-worker".into())
            .spawn(move || {
                worker_loop(&mut driver, &slot_bg, &state_bg, &stop_bg);
            })
            .expect("spawn wf-navmesh-worker thread");

        Self {
            slot,
            state,
            stop,
            handle: Some(handle),
        }
    }

    /// Registers the active mission geometry. If `Arc::ptr_eq` differs from the previous world,
    /// clears the published snapshot and triggers `driver.reset_world()` + queue rebuild.
    pub fn set_world(&self, geom: Arc<Geometry>, origin: [f32; 3], tile_size_m: f32) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        let same_world = st
            .world
            .as_ref()
            .is_some_and(|w| Arc::ptr_eq(&w.geom, &geom));
        if same_world {
            if let Some(w) = st.world.as_mut() {
                w.origin = origin;
                w.tile_size_m = tile_size_m;
            }
            return;
        }
        let next_gen = st.world.as_ref().map_or(1, |w| w.gen.wrapping_add(1));
        st.world = Some(WorldInput {
            geom,
            origin,
            tile_size_m,
            gen: next_gen,
        });
        self.slot.store(None);
        cvar.notify_all();
    }

    /// Updates the player/goal focus used to prioritize tiles within [`PRIORITY_RADIUS_M`].
    pub fn set_focus(&self, player: [f32; 3], goal: Option<[f32; 3]>) {
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.focus = Some(Focus { player, goal });
        cvar.notify_all();
    }

    /// Returns the latest published snapshot (`None` until at least one tile is baked for the active world).
    pub fn snapshot(&self) -> Option<Arc<D::Snapshot>> {
        self.slot.load().as_ref().clone()
    }

    /// Exposes the underlying `ArcSlot` for wait-free `load_if_newer` polling on the 60 Hz loop.
    pub fn slot(&self) -> &ArcSlot<Option<Arc<D::Snapshot>>> {
        &self.slot
    }
}

impl<D: TileBakeDriver> Drop for NavMeshWorker<D> {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.state;
        // Acquire mutex before setting stop flag so the worker cannot miss the wakeup.
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        self.stop.store(true, Ordering::Release);
        cvar.notify_all();
        drop(_guard);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn tile_focus_dist_xz(coord: TileCoord, origin: [f32; 3], tile_size_m: f32, focus: Option<Focus>) -> f32 {
    let cx = origin[0] + (coord.tx as f32 + 0.5) * tile_size_m;
    let cz = origin[2] + (coord.tz as f32 + 0.5) * tile_size_m;
    match focus {
        Some(f) => {
            let dp = (cx - f.player[0]).hypot(cz - f.player[2]);
            match f.goal {
                Some(g) => dp.min((cx - g[0]).hypot(cz - g[2])),
                None => dp,
            }
        }
        None => (cx - origin[0]).hypot(cz - origin[2]),
    }
}

fn pick_next_tile(
    pending: &mut Vec<TileCoord>,
    origin: [f32; 3],
    tile_size_m: f32,
    focus: Option<Focus>,
) -> Option<TileCoord> {
    if pending.is_empty() {
        return None;
    }
    let mut best_idx = 0usize;
    let mut best_priority = false;
    let mut best_dist = f32::INFINITY;

    for (idx, &coord) in pending.iter().enumerate() {
        let d = tile_focus_dist_xz(coord, origin, tile_size_m, focus);
        let in_priority = d <= PRIORITY_RADIUS_M;
        let better = match (in_priority, best_priority) {
            (true, false) => true,
            (false, true) => false,
            _ => d < best_dist,
        };
        if better {
            best_idx = idx;
            best_priority = in_priority;
            best_dist = d;
        }
    }

    Some(pending.swap_remove(best_idx))
}

fn player_dist_xz(coord: TileCoord, origin: [f32; 3], tile_size_m: f32, focus: Option<Focus>) -> f32 {
    let cx = origin[0] + (coord.tx as f32 + 0.5) * tile_size_m;
    let cz = origin[2] + (coord.tz as f32 + 0.5) * tile_size_m;
    match focus {
        Some(f) => (cx - f.player[0]).hypot(cz - f.player[2]),
        None => (cx - origin[0]).hypot(cz - origin[2]),
    }
}

fn split_immediate_batch(
    pending: &mut Vec<TileCoord>,
    origin: [f32; 3],
    tile_size_m: f32,
    focus: Option<Focus>,
) -> Vec<TileCoord> {
    let mut immediate = Vec::new();
    let mut rest = Vec::with_capacity(pending.len());
    for coord in pending.drain(..) {
        if player_dist_xz(coord, origin, tile_size_m, focus) <= IMMEDIATE_PRIORITY_RADIUS_M {
            immediate.push(coord);
        } else {
            rest.push(coord);
        }
    }
    rest.sort_by(|&a, &b| {
        tile_focus_dist_xz(a, origin, tile_size_m, focus)
            .total_cmp(&tile_focus_dist_xz(b, origin, tile_size_m, focus))
    });
    if immediate.is_empty() && !rest.is_empty() {
        let take = rest.len().min(8);
        immediate.extend(rest.drain(..take));
    }
    *pending = rest;
    immediate
}

fn worker_loop<D: TileBakeDriver>(
    driver: &mut D,
    slot: &ArcSlot<Option<Arc<D::Snapshot>>>,
    state: &(Mutex<SharedState>, Condvar),
    stop: &AtomicBool,
) {
    let (lock, cvar) = state;
    let mut active_gen: u64 = 0;
    let mut active_geom: Option<Arc<Geometry>> = None;
    let mut pending: Vec<TileCoord> = Vec::new();
    let mut did_immediate_batch = false;
    let mut pending_links = false;

    loop {
        if stop.load(Ordering::Acquire) {
            break;
        }

        let (need_reset, next_world, focus) = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                let world_changed = st
                    .world
                    .as_ref()
                    .is_some_and(|w| w.gen != active_gen);
                if world_changed {
                    let w = st.world.as_ref().unwrap();
                    break (
                        true,
                        Some((Arc::clone(&w.geom), w.origin, w.tile_size_m, w.gen)),
                        st.focus,
                    );
                }
                if !pending.is_empty() || pending_links {
                    let w = st.world.as_ref().unwrap();
                    break (
                        false,
                        Some((Arc::clone(&w.geom), w.origin, w.tile_size_m, w.gen)),
                        st.focus,
                    );
                }
                st = cvar.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };

        let Some((geom, origin, tile_size_m, gen)) = next_world else {
            continue;
        };

        if need_reset {
            driver.reset_world();
            slot.store(None);
            let mut seen = HashSet::new();
            pending = driver
                .tile_grid(&geom)
                .into_iter()
                .filter(|c| seen.insert(*c))
                .collect();
            active_geom = Some(Arc::clone(&geom));
            active_gen = gen;
            did_immediate_batch = false;
            pending_links = false;
            if pending.is_empty() {
                continue;
            }
        }

        let bake_geom = active_geom.as_ref().unwrap_or(&geom);
        let snap = if driver.supports_parallel_batch() {
            if !pending.is_empty() {
                let batch = if !did_immediate_batch {
                    did_immediate_batch = true;
                    split_immediate_batch(&mut pending, origin, tile_size_m, focus)
                } else {
                    std::mem::take(&mut pending)
                };
                if batch.is_empty() {
                    continue;
                }
                pending_links = true;
                driver.bake_batch_base(bake_geom, &batch)
            } else if pending_links {
                pending_links = false;
                driver.finalize_batch_links(bake_geom)
            } else {
                continue;
            }
        } else {
            let Some(coord) = pick_next_tile(&mut pending, origin, tile_size_m, focus) else {
                continue;
            };
            driver.bake_and_mount(bake_geom, coord)
        };

        if stop.load(Ordering::Acquire) {
            break;
        }

        if let Some(snap) = snap {
            // Only publish if no newer world superseded this generation while baking.
            let st = lock.lock().unwrap_or_else(|e| e.into_inner());
            let still_current = st.world.as_ref().is_some_and(|w| w.gen == active_gen);
            if still_current {
                slot.store(Some(snap));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};
    use wf_spatial::landscape::LandscapeGeometryBuilder;

    fn empty_geom() -> Arc<Geometry> {
        Arc::new(LandscapeGeometryBuilder::new().build())
    }

    #[derive(Debug, Clone)]
    struct MockSnapshot {
        baked: Vec<TileCoord>,
    }

    struct MockDriver {
        grid: Vec<TileCoord>,
        baked_log: Arc<Mutex<Vec<TileCoord>>>,
        resets: Arc<AtomicUsize>,
        mounted: Vec<TileCoord>,
        bake_delay: Duration,
    }

    impl MockDriver {
        fn new(grid: Vec<TileCoord>, bake_delay: Duration) -> (Self, Arc<Mutex<Vec<TileCoord>>>, Arc<AtomicUsize>) {
            let baked_log = Arc::new(Mutex::new(Vec::new()));
            let resets = Arc::new(AtomicUsize::new(0));
            let driver = Self {
                grid,
                baked_log: Arc::clone(&baked_log),
                resets: Arc::clone(&resets),
                mounted: Vec::new(),
                bake_delay,
            };
            (driver, baked_log, resets)
        }
    }

    impl TileBakeDriver for MockDriver {
        type Snapshot = MockSnapshot;

        fn tile_grid(&self, _geom: &Geometry) -> Vec<TileCoord> {
            self.grid.clone()
        }

        fn bake_and_mount(
            &mut self,
            _geom: &Geometry,
            coord: TileCoord,
        ) -> Option<Arc<Self::Snapshot>> {
            if !self.bake_delay.is_zero() {
                thread::sleep(self.bake_delay);
            }
            self.mounted.push(coord);
            self.baked_log.lock().unwrap().push(coord);
            Some(Arc::new(MockSnapshot {
                baked: self.mounted.clone(),
            }))
        }

        fn reset_world(&mut self) {
            self.mounted.clear();
            self.resets.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if pred() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        pred()
    }

    #[test]
    fn prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot() {
        let tile_size = 20.0;
        let origin = [0.0, 0.0, 0.0];
        // Near player (10, 0, 10): (0,0) dist=0m, (1,0) dist=20m, (2,0) dist=40m
        // Near goal (210, 0, 10): (10,0) dist=0m, (9,0) dist=20m
        // Far from both: (5,5) dist>100m, (15,15) dist>200m
        let near_player = [
            TileCoord { tx: 0, tz: 0 },
            TileCoord { tx: 1, tz: 0 },
            TileCoord { tx: 2, tz: 0 },
        ];
        let near_goal = [
            TileCoord { tx: 10, tz: 0 },
            TileCoord { tx: 9, tz: 0 },
        ];
        let far = [
            TileCoord { tx: 5, tz: 5 },
            TileCoord { tx: 15, tz: 15 },
        ];
        // Supply far tiles first in grid to prove priority queue overrides input order.
        let grid = vec![
            far[1],
            far[0],
            near_player[2],
            near_goal[1],
            near_player[1],
            near_goal[0],
            near_player[0],
        ];
        let total = grid.len();
        let (driver, baked_log, _) = MockDriver::new(grid, Duration::from_millis(2));
        let worker = NavMeshWorker::spawn(driver);

        // Set focus BEFORE set_world so the first tile picked uses focus immediately.
        worker.set_focus([10.0, 0.0, 10.0], Some([210.0, 0.0, 10.0]));
        worker.set_world(empty_geom(), origin, tile_size);

        assert!(
            wait_until(Duration::from_secs(2), || {
                worker.snapshot().is_some_and(|s| s.baked.len() == total)
            }),
            "worker must drain all {total} mission tiles into RAM"
        );

        let order = baked_log.lock().unwrap().clone();
        assert_eq!(order.len(), total);

        // All 5 priority tiles (<= 64m of player or goal) must be baked before both far tiles.
        let priority_set: HashSet<TileCoord> =
            near_player.into_iter().chain(near_goal).collect();
        for &c in &order[..5] {
            assert!(
                priority_set.contains(&c),
                "expected priority tile <=64m in first 5, got {c:?} in order {order:?}"
            );
        }
        assert!(
            order[5..].iter().all(|c| !priority_set.contains(c)),
            "far tiles must be drained after priority window: {order:?}"
        );

        // ArcSlot must expose the full accumulated snapshot without eviction.
        let snap = worker.snapshot().expect("published snapshot");
        assert_eq!(snap.baked.len(), total);
        assert!(worker.slot().seq() >= total as u64);
    }

    #[test]
    fn world_pointer_change_resets_driver_and_rebuilds_without_stale_leak() {
        let grid = vec![
            TileCoord { tx: 0, tz: 0 },
            TileCoord { tx: 1, tz: 0 },
            TileCoord { tx: 2, tz: 0 },
        ];
        let (driver, _, resets) = MockDriver::new(grid.clone(), Duration::from_millis(2));
        let worker = NavMeshWorker::spawn(driver);

        let geom1 = empty_geom();
        worker.set_focus([10.0, 0.0, 10.0], None);
        worker.set_world(Arc::clone(&geom1), [0.0, 0.0, 0.0], 20.0);

        assert!(wait_until(Duration::from_secs(2), || {
            worker.snapshot().is_some_and(|s| s.baked.len() == grid.len())
        }));
        assert_eq!(resets.load(Ordering::SeqCst), 1);

        // Calling set_world with the SAME Arc pointer must NOT reset the world.
        worker.set_world(Arc::clone(&geom1), [0.0, 0.0, 0.0], 20.0);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(resets.load(Ordering::SeqCst), 1);

        // Calling set_world with a NEW Arc<Geometry> must clear snapshot, call reset_world(), and rebuild.
        let geom2 = empty_geom();
        assert!(!Arc::ptr_eq(&geom1, &geom2));
        worker.set_world(geom2, [0.0, 0.0, 0.0], 20.0);

        assert!(wait_until(Duration::from_secs(2), || {
            resets.load(Ordering::SeqCst) == 2
                && worker.snapshot().is_some_and(|s| s.baked.len() == grid.len())
        }));
        assert_eq!(resets.load(Ordering::SeqCst), 2);
        let snap = worker.snapshot().expect("rebuilt snapshot");
        assert_eq!(
            snap.baked.len(),
            grid.len(),
            "no stale tiles from previous world may remain"
        );
    }

    #[test]
    fn drop_shuts_down_cleanly_while_idle_and_while_baking() {
        // Case 1: Drop while idle (no world ever set).
        let (driver_idle, _, _) = MockDriver::new(Vec::new(), Duration::ZERO);
        let worker_idle = NavMeshWorker::spawn(driver_idle);
        let t0 = Instant::now();
        drop(worker_idle);
        assert!(
            t0.elapsed() < Duration::from_secs(1),
            "idle worker drop must not hang"
        );

        // Case 2: Drop mid-queue while baking.
        let grid: Vec<TileCoord> = (0..100).map(|tx| TileCoord { tx, tz: 0 }).collect();
        let (driver_busy, _, _) = MockDriver::new(grid, Duration::from_millis(5));
        let worker_busy = NavMeshWorker::spawn(driver_busy);
        worker_busy.set_world(empty_geom(), [0.0, 0.0, 0.0], 20.0);
        assert!(wait_until(Duration::from_secs(1), || {
            worker_busy.snapshot().is_some()
        }));
        let t1 = Instant::now();
        drop(worker_busy);
        assert!(
            t1.elapsed() < Duration::from_secs(1),
            "busy worker drop must join promptly without draining all 100 tiles"
        );
    }

    #[derive(Debug, Clone)]
    struct BatchSnapshot {
        baked: Vec<TileCoord>,
        linked: bool,
    }

    struct BatchMockDriver {
        grid: Vec<TileCoord>,
        batches: Arc<Mutex<Vec<Vec<TileCoord>>>>,
        link_calls: Arc<AtomicUsize>,
        mounted: Vec<TileCoord>,
    }

    impl TileBakeDriver for BatchMockDriver {
        type Snapshot = BatchSnapshot;

        fn tile_grid(&self, _geom: &Geometry) -> Vec<TileCoord> {
            self.grid.clone()
        }

        fn bake_and_mount(
            &mut self,
            _geom: &Geometry,
            coord: TileCoord,
        ) -> Option<Arc<Self::Snapshot>> {
            self.mounted.push(coord);
            Some(Arc::new(BatchSnapshot {
                baked: self.mounted.clone(),
                linked: false,
            }))
        }

        fn supports_parallel_batch(&self) -> bool {
            true
        }

        fn bake_batch_base(
            &mut self,
            _geom: &Geometry,
            coords: &[TileCoord],
        ) -> Option<Arc<Self::Snapshot>> {
            self.batches.lock().unwrap().push(coords.to_vec());
            self.mounted.extend_from_slice(coords);
            Some(Arc::new(BatchSnapshot {
                baked: self.mounted.clone(),
                linked: false,
            }))
        }

        fn finalize_batch_links(&mut self, _geom: &Geometry) -> Option<Arc<Self::Snapshot>> {
            self.link_calls.fetch_add(1, Ordering::SeqCst);
            Some(Arc::new(BatchSnapshot {
                baked: self.mounted.clone(),
                linked: true,
            }))
        }

        fn reset_world(&mut self) {
            self.mounted.clear();
        }
    }

    #[test]
    fn parallel_batch_driver_publishes_immediate_player_priority_first_then_full_mission_and_links() {
        let tile_size = 20.0;
        let origin = [0.0, 0.0, 0.0];
        let near_player = [
            TileCoord { tx: 0, tz: 0 }, // dist 0 m
            TileCoord { tx: 1, tz: 0 }, // dist 20 m
        ];
        let mid_far = [
            TileCoord { tx: 4, tz: 0 }, // dist 80 m
            TileCoord { tx: 8, tz: 4 }, // dist >160 m
        ];
        let grid = vec![mid_far[1], mid_far[0], near_player[1], near_player[0]];
        let batches = Arc::new(Mutex::new(Vec::new()));
        let link_calls = Arc::new(AtomicUsize::new(0));
        let driver = BatchMockDriver {
            grid: grid.clone(),
            batches: Arc::clone(&batches),
            link_calls: Arc::clone(&link_calls),
            mounted: Vec::new(),
        };

        let worker = NavMeshWorker::spawn(driver);
        worker.set_focus([10.0, 0.0, 10.0], Some([170.0, 0.0, 90.0]));
        worker.set_world(empty_geom(), origin, tile_size);

        assert!(
            wait_until(Duration::from_secs(2), || {
                worker
                    .snapshot()
                    .is_some_and(|s| s.linked && s.baked.len() == grid.len())
            }),
            "parallel batch worker must complete base batches and Pass-2 links"
        );

        let recorded = batches.lock().unwrap().clone();
        assert_eq!(recorded.len(), 2, "expected Stage 1 immediate batch + Stage 2 rest batch: {recorded:?}");
        let near_set: HashSet<TileCoord> = near_player.into_iter().collect();
        assert!(
            recorded[0].iter().all(|c| near_set.contains(c)) && recorded[0].len() == near_set.len(),
            "Stage 1 batch must contain immediate <=40m player tiles first: {:?}",
            recorded[0]
        );
        assert_eq!(link_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks() {
        use wf_spatial::navmesh::{plan_indoor_corridor, IndoorCorridorQuery, NavMeshQueryBackend};
        use wf_spatial::reachability::ReachabilityTable;

        // 3-tile 56 m corridor with a 1.15 m narrow doorway at x=20 and a +3.2 m balcony at x=46.
        let mut b = LandscapeGeometryBuilder::new();
        b.add_static_box([0.0, -0.5, -4.0], [44.0, 0.0, 4.0]);
        b.add_static_box([19.8, 0.0, -4.0], [20.2, 3.5, -0.58]);
        b.add_static_box([19.8, 0.0, 0.58], [20.2, 3.5, 4.0]);
        b.add_static_box([45.0, 2.7, -4.0], [56.0, 3.2, 4.0]);
        let geom = Arc::new(b.build());

        let driver = crate::runtime::IndoorNavMeshDriver::default();
        let tile_size = driver.tile_size_m();
        let origin = wf_spatial::navmesh::level_bounds(&geom).unwrap().0;
        let worker = Arc::new(NavMeshWorker::spawn(driver));

        // Concurrent reader threads query snapshots while the worker bakes Stage 1 -> Stage 2 -> Stage 3.
        let reader_stop = Arc::new(AtomicBool::new(false));
        let mut readers = Vec::new();
        for _ in 0..2 {
            let w = Arc::clone(&worker);
            let g = Arc::clone(&geom);
            let st = Arc::clone(&reader_stop);
            readers.push(thread::spawn(move || {
                let reach = ReachabilityTable::default_calibrated();
                while !st.load(Ordering::Relaxed) {
                    if let Some(nav) = w.snapshot() {
                        let _ = plan_indoor_corridor(&IndoorCorridorQuery {
                            geom: &g,
                            navmesh: Some(nav.as_ref()),
                            start: [2.0, 0.0, 0.0],
                            goal: [52.0, 3.2, 0.0],
                            dynamics: &[],
                            pits: &[],
                            reach,
                            allow_flight_los: false,
                            sheer_climb_max_dy: 14.0,
                        });
                    }
                    thread::yield_now();
                }
            }));
        }

        worker.set_focus([2.0, 0.0, 0.0], Some([52.0, 3.2, 0.0]));
        worker.set_world(Arc::clone(&geom), origin, tile_size);

        let reach = ReachabilityTable::default_calibrated();
        let full_ok = wait_until(Duration::from_secs(5), || {
            let Some(nav) = worker.snapshot() else {
                return false;
            };
            if nav.baked_tile_count() < 3 || !nav.has_tile_at([52.0, 3.2, 0.0]) {
                return false;
            }
            plan_indoor_corridor(&IndoorCorridorQuery {
                geom: &geom,
                navmesh: Some(nav.as_ref()),
                start: [2.0, 0.0, 0.0],
                goal: [52.0, 3.2, 0.0],
                dynamics: &[],
                pits: &[],
                reach,
                allow_flight_los: false,
                sheer_climb_max_dy: 14.0,
            })
            .is_some_and(|p| p.reached_goal && !p.partial && !p.segments.is_empty() && p.jumps.iter().any(|&j| j))
        });

        reader_stop.store(true, Ordering::Relaxed);
        for h in readers {
            h.join().expect("reader thread must not panic or deadlock");
        }
        assert!(
            full_ok,
            "parallel IndoorNavMeshWorker must mount all tiles + Pass-2 climb links and connect start -> balcony"
        );
    }
}

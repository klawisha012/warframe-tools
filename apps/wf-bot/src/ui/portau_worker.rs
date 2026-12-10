//! Background **Portau** ("Порто") CV + Expectiminimax solver + safe drag-and-drop worker
//! (ADR-0032).
//!
//! Zero captures / zero CPU while `PortauMode::Off`. Autoplay always runs through
//! `InputLeaseOwner::UiModalOrConsole` gated by **Focus Guard**.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wf_autopilot::portau::{
    infer_remaining_deck, solve_with_known_deck, Card, EvaluatedMove, ForecastStep,
    PortauDeckTracker, PortauMove, PortauState, SlotState, SolverConfig, BOARD_SLOTS,
    DECK_BUCKETS, HAND_SIZE, RANK_LABELS,
};
use wf_proto::{
    PortauEspHintDto, PortauForecastStepDto, PortauMode, PortauMoveDto, PortauMoveKindDto,
    PortauOverrideRequest, PortauSlotDto, PortauStateDto,
};

use crate::aim;
use crate::runtime::input_lease::{global_input_lease, InputLeaseOwner};
use crate::ui::capture::{capture_client_roi, find_warframe_window, NormRect, RgbaFrame};
use crate::ui::ocr_worker::{PaddleOcrWorker, PortauPaddleScan};
use crate::ui::portau_vision::{frame_fingerprint, PortauLayout};
use crate::Shared;

const POLL_INTERVAL: Duration = Duration::from_millis(260);
const AUTOPLAY_COOLDOWN: Duration = Duration::from_millis(950);
const REMATCH_INITIAL_DELAY: Duration = Duration::from_millis(2000);
const REMATCH_RETRY_COOLDOWN: Duration = Duration::from_millis(1800);
const DRAG_STEPS: usize = 20;

struct PortauInner {
    mode: PortauMode,
    state_dto: PortauStateDto,
    game: PortauState,
    known_deck: Vec<Card>,
    tracker: PortauDeckTracker,
    manual_override: bool,
    force_rescan: bool,
    last_fingerprint: u64,
    last_layout: PortauLayout,
    last_autoplay_at: Option<Instant>,
    /// True while the current match is finished (`state >= 4` or all 13 slots filled).
    match_finished: bool,
    match_finished_at: Option<Instant>,
    last_rematch_click_at: Option<Instant>,
    rematch_attempts: u8,
    /// Tracks consecutive identical PaddleOCR parses so transient animation frames never trigger moves.
    stable_scan_hash: u64,
    stable_scan_hits: u8,
    started: bool,
}

impl Default for PortauInner {
    fn default() -> Self {
        Self {
            mode: PortauMode::Off,
            state_dto: PortauStateDto::default(),
            game: PortauState::default(),
            known_deck: Vec::new(),
            tracker: PortauDeckTracker::default(),
            manual_override: false,
            force_rescan: false,
            last_fingerprint: 0,
            last_layout: PortauLayout::for_aspect(16.0 / 9.0),
            last_autoplay_at: None,
            match_finished: false,
            match_finished_at: None,
            last_rematch_click_at: None,
            rematch_attempts: 0,
            stable_scan_hash: 0,
            stable_scan_hits: 0,
            started: false,
        }
    }
}

pub struct PortauRuntime {
    inner: Mutex<PortauInner>,
    wake: Condvar,
}

impl PortauRuntime {
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<PortauRuntime> = OnceLock::new();
        GLOBAL.get_or_init(|| Self {
            inner: Mutex::new(PortauInner::default()),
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
            .name("portau-worker".into())
            .spawn(move || self.run_loop(shared))
            .expect("spawn portau-worker thread");
    }

    pub fn current_state(&self) -> PortauStateDto {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state_dto
            .clone()
    }

    pub fn current_esp_hint(&self) -> Option<PortauEspHintDto> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.mode == PortauMode::Off {
            return None;
        }
        g.state_dto.esp_hint.clone()
    }

    pub fn set_mode(&self, mode: PortauMode) -> PortauStateDto {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.mode = mode;
        g.state_dto.mode = mode;
        g.last_error_clear();
        if mode == PortauMode::Off {
            g.update_match_finished(false, Instant::now());
            g.state_dto.status = "Выключено".to_owned();
            g.state_dto.esp_hint = None;
            g.force_rescan = false;
        } else {
            g.force_rescan = true;
            if g.manual_override {
                recompute_solution(&mut g);
            } else {
                g.state_dto.status = match mode {
                    PortauMode::Advisor => "Советник: ожидание стола Порто...".to_owned(),
                    PortauMode::Autoplay => "Автоигра: ожидание стола Порто...".to_owned(),
                    PortauMode::Off => "Выключено".to_owned(),
                };
            }
        }
        let dto = g.state_dto.clone();
        self.wake.notify_all();
        dto
    }

    pub fn cancel_if_running(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.mode != PortauMode::Off {
            g.update_match_finished(false, Instant::now());
            g.mode = PortauMode::Off;
            g.state_dto.mode = PortauMode::Off;
            g.state_dto.status = "Остановлено (/cancel)".to_owned();
            g.state_dto.esp_hint = None;
            self.wake.notify_all();
        }
    }

    pub fn request_rescan(&self) -> PortauStateDto {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.manual_override = false;
        g.state_dto.manual_override = false;
        g.last_fingerprint = 0;
        g.force_rescan = true;
        if g.mode == PortauMode::Off {
            g.mode = PortauMode::Advisor;
            g.state_dto.mode = PortauMode::Advisor;
        }
        g.state_dto.status = "Пересканирование стола...".to_owned();
        let dto = g.state_dto.clone();
        self.wake.notify_all();
        dto
    }

    pub fn apply_override(&self, req: PortauOverrideRequest) -> PortauStateDto {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if req.clear {
            g.manual_override = false;
            g.state_dto.manual_override = false;
            g.last_fingerprint = 0;
            g.force_rescan = true;
            g.state_dto.status = if g.mode == PortauMode::Off {
                "Выключено".to_owned()
            } else {
                "Возврат к живому CV...".to_owned()
            };
            let dto = g.state_dto.clone();
            self.wake.notify_all();
            return dto;
        }

        if let Some(board) = req.board {
            for i in 0..BOARD_SLOTS {
                g.game.board[i] = dto_to_slot(board[i]);
            }
        }
        if let Some(hand) = req.my_hand {
            for i in 0..HAND_SIZE {
                g.game.hands[0][i] = Card::parse(&hand[i]).unwrap_or(Card::Empty);
            }
        }
        if let Some(hand) = req.opp_hand {
            for i in 0..HAND_SIZE {
                g.game.hands[1][i] = Card::parse(&hand[i]).unwrap_or(Card::Empty);
            }
        }
        if let Some(s) = req.my_score {
            g.game.scores[0] = s;
        }
        if let Some(s) = req.opp_score {
            g.game.scores[1] = s;
        }
        if let Some(my_turn) = req.my_turn {
            g.game.turn = if my_turn { 0 } else { 1 };
        }
        if let Some(sw) = req.my_swaps_left {
            g.game.swaps_left[0] = sw.min(4);
            g.tracker.set_swaps_left(0, sw);
        }
        if let Some(sw) = req.opp_swaps_left {
            g.game.swaps_left[1] = sw.min(4);
            g.tracker.set_swaps_left(1, sw);
        }

        g.game.deck = infer_remaining_deck(&g.game.board, &g.game.hands);
        g.known_deck.clear();
        g.manual_override = true;
        g.state_dto.manual_override = true;
        g.state_dto.detected = true;
        if g.mode == PortauMode::Off {
            g.mode = PortauMode::Advisor;
            g.state_dto.mode = PortauMode::Advisor;
        }
        recompute_solution(&mut g);
        let dto = g.state_dto.clone();
        self.wake.notify_all();
        dto
    }

    pub fn save_debug_frame(&self, shared: &RwLock<Shared>, out_dir: &Path) -> Result<PortauStateDto, String> {
        let frame = capture_live_frame(shared)?;
        std::fs::create_dir_all(out_dir).map_err(|e| format!("create debug dir: {e}"))?;
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path = out_dir.join(format!("portau_debug_{ts}.png"));
        let _ = scan_frame_portau_paddle(&frame, Some(&path))?;

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.state_dto.last_debug_path = Some(path.to_string_lossy().into_owned());
        g.state_dto.last_error = None;
        Ok(g.state_dto.clone())
    }

    fn run_loop(&self, shared: Arc<RwLock<Shared>>) {
        loop {
            let (mode, manual_override, force_rescan, prev_fp) = {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                while g.mode == PortauMode::Off {
                    g = self.wake.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                let force = g.force_rescan;
                g.force_rescan = false;
                (g.mode, g.manual_override, force, g.last_fingerprint)
            };

            if !manual_override {
                self.poll_vision_once(&shared, mode, force_rescan, prev_fp);
            }

            if mode == PortauMode::Autoplay {
                self.maybe_execute_autoplay(&shared);
            }

            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.mode != PortauMode::Off && !g.force_rescan {
                let (next_g, _) = self
                    .wake
                    .wait_timeout(g, POLL_INTERVAL)
                    .unwrap_or_else(|e| e.into_inner());
                g = next_g;
            }
            drop(g);
        }
    }

    fn poll_vision_once(
        &self,
        shared: &RwLock<Shared>,
        mode: PortauMode,
        force_rescan: bool,
        prev_fp: u64,
    ) {
        // 1. Primary path: read exact Portau match state directly from Warframe's Lua VM memory.
        //    OCR is only invoked in Autoplay mode (for pixel-accurate drag-and-drop coordinates)
        //    or as a fallback if memory discovery fails.
        let mem_ctx = {
            let s = shared.read().unwrap_or_else(|e| e.into_inner());
            s.snapshot.as_ref().map(|snap| (snap.pid, snap.rect))
        };
        if let Some((pid, rect)) = mem_ctx {
            match wf_mem::portau_reader::read_live_portau(pid) {
                Ok(Some(mem_snap)) => {
                    let mut board = [SlotState::Empty; BOARD_SLOTS];
                    for i in 0..BOARD_SLOTS {
                        board[i] = match mem_snap.board[i] {
                            1 => SlotState::Normal,
                            2 => SlotState::Joker,
                            _ => SlotState::Empty,
                        };
                    }
                    let decode_card = |c: u8| match c {
                        1..=13 => Card::Rank(c - 1),
                        14 => Card::Joker,
                        _ => Card::Empty,
                    };
                    let my_hand = std::array::from_fn(|i| decode_card(mem_snap.my_hand[i]));
                    let opp_hand = std::array::from_fn(|i| decode_card(mem_snap.opp_hand[i]));
                    let turn = if mem_snap.my_turn { 0 } else { 1 };
                    let scan_sig = hash_portau_scan(
                        &board,
                        &my_hand,
                        &opp_hand,
                        mem_snap.my_score,
                        mem_snap.opp_score,
                        turn,
                    ) ^ ((mem_snap.fresh_mask as u64) << 40)
                        ^ ((mem_snap.deck_order.len() as u64) << 48)
                        ^ (((mem_snap.state as u8) as u64) << 56);

                    {
                        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        if g.mode == PortauMode::Off || g.manual_override {
                            return;
                        }
                        if !force_rescan && g.state_dto.detected && scan_sig == g.stable_scan_hash {
                            return;
                        }
                    }

                    let aspect = if rect[2] > 0 && rect[3] > 0 {
                        rect[2] as f32 / rect[3] as f32
                    } else {
                        16.0 / 9.0
                    };
                    let mut dyn_layout = PortauLayout::for_aspect(aspect);

                    // In Autoplay mode, calibrate drag-and-drop coordinates via OCR on our turn.
                    if mode == PortauMode::Autoplay && turn == 0 && mem_snap.active {
                        if let Ok(frame) = capture_live_frame(shared) {
                            if let Ok(scan) = scan_frame_portau_paddle(&frame, None) {
                                if scan.detected {
                                    dyn_layout.board_slots = scan.board_slots_xy;
                                    dyn_layout.my_hand = scan.my_hand_xy;
                                    dyn_layout.swap_one = scan.swap_one_xy;
                                    dyn_layout.swap_all = scan.swap_all_xy;
                                }
                            }
                        }
                    }

                    let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if g.mode == PortauMode::Off || g.manual_override {
                        return;
                    }
                    g.stable_scan_hash = scan_sig;
                    g.stable_scan_hits = 2;
                    g.last_layout = dyn_layout;
                    g.state_dto.detected = true;
                    g.state_dto.last_error = None;
                    g.game = g.tracker.observe(
                        board,
                        [my_hand, opp_hand],
                        [mem_snap.my_score, mem_snap.opp_score],
                        turn,
                    );
                    let finished = !mem_snap.active || g.game.is_terminal();
                    g.update_match_finished(finished, Instant::now());
                    g.game.swaps_left[0] = mem_snap.my_swaps_left.min(4);
                    g.game.swaps_left[1] = mem_snap.opp_swaps_left.min(4);
                    g.game.fresh_mask[0] = mem_snap.fresh_mask;
                    g.tracker.set_swaps_left(0, mem_snap.my_swaps_left);
                    g.tracker.set_swaps_left(1, mem_snap.opp_swaps_left);
                    g.known_deck = mem_snap
                        .deck_order
                        .iter()
                        .map(|&c| decode_card(c))
                        .filter(|&c| c != Card::Empty)
                        .collect();
                    if !g.known_deck.is_empty() {
                        let mut exact_deck = [0u8; DECK_BUCKETS];
                        for &c in &g.known_deck {
                            if let Some(b) = c.bucket() {
                                exact_deck[b] = exact_deck[b].saturating_add(1);
                            }
                        }
                        g.game.deck = exact_deck;
                    }
                    recompute_solution(&mut g);
                    return;
                }
                Ok(None) => {
                    let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if g.mode != PortauMode::Off && !g.manual_override {
                        g.update_match_finished(false, Instant::now());
                        g.state_dto.detected = false;
                        g.state_dto.esp_hint = None;
                        g.state_dto.best_move = None;
                        g.state_dto.ranked_moves.clear();
                        g.state_dto.forecast.clear();
                        g.state_dto.status = match mode {
                            PortauMode::Advisor => "Советник: ожидание стола Порто...".to_owned(),
                            PortauMode::Autoplay => "Автоигра: ожидание стола Порто...".to_owned(),
                            PortauMode::Off => "Выключено".to_owned(),
                        };
                        g.state_dto.last_error = None;
                    }
                    return;
                }
                Err(_) => {
                    // Fallback to full PaddleOCR CV path if memory Lua discovery is unavailable.
                }
            }
        }

        let frame = match capture_live_frame(shared) {
            Ok(f) => f,
            Err(err) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if g.mode != PortauMode::Off && !g.manual_override {
                    g.state_dto.detected = false;
                    g.state_dto.esp_hint = None;
                    g.state_dto.status = "Ожидание окна Warframe...".to_owned();
                    g.state_dto.last_error = Some(err);
                }
                return;
            }
        };

        let fp = frame_fingerprint(&frame);
        if !force_rescan && fp == prev_fp {
            return;
        }

        let scan = match scan_frame_portau_paddle(&frame, None) {
            Ok(s) => s,
            Err(err) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.state_dto.last_error = Some(err);
                return;
            }
        };

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.mode == PortauMode::Off || g.manual_override {
            return;
        }
        g.last_fingerprint = fp;
        if !scan.detected {
            g.state_dto.detected = false;
            g.state_dto.esp_hint = None;
            g.state_dto.best_move = None;
            g.state_dto.ranked_moves.clear();
            g.state_dto.forecast.clear();
            g.state_dto.status = match mode {
                PortauMode::Advisor => "Советник: ожидание стола Порто...".to_owned(),
                PortauMode::Autoplay => "Автоигра: ожидание стола Порто...".to_owned(),
                PortauMode::Off => "Выключено".to_owned(),
            };
            g.state_dto.last_error = None;
            return;
        }

        let mut dyn_layout = PortauLayout::for_aspect(frame.aspect_w_over_h());
        dyn_layout.board_slots = scan.board_slots_xy;
        dyn_layout.my_hand = scan.my_hand_xy;
        dyn_layout.swap_one = scan.swap_one_xy;
        dyn_layout.swap_all = scan.swap_all_xy;
        g.last_layout = dyn_layout;
        g.state_dto.detected = true;
        g.state_dto.last_error = None;

        let mut board = [SlotState::Empty; BOARD_SLOTS];
        for i in 0..BOARD_SLOTS {
            board[i] = match scan.board[i].as_str() {
                "normal" => SlotState::Normal,
                "joker" => SlotState::Joker,
                _ => SlotState::Empty,
            };
        }
        let mut my_hand = [Card::Empty; HAND_SIZE];
        let mut opp_hand = [Card::Empty; HAND_SIZE];
        for i in 0..HAND_SIZE {
            my_hand[i] = Card::parse(&scan.my_hand[i]).unwrap_or(Card::Empty);
            opp_hand[i] = Card::parse(&scan.opp_hand[i]).unwrap_or(Card::Empty);
        }

        let my_score = scan.my_score.unwrap_or(g.game.scores[0]);
        let opp_score = scan.opp_score.unwrap_or(g.game.scores[1]);
        let turn = match scan.my_turn {
            Some(true) => 0,
            Some(false) => 1,
            None => g.game.turn,
        };

        // Guard against partial/mid-animation frames: require all 4 cards in active player's hand
        // to be recognized cleanly and match across 2 consecutive scans before publishing ESP / Autoplay!
        let scan_sig = hash_portau_scan(&board, &my_hand, &opp_hand, my_score, opp_score, turn);
        if scan_sig == g.stable_scan_hash {
            g.stable_scan_hits = g.stable_scan_hits.saturating_add(1);
        } else {
            g.stable_scan_hash = scan_sig;
            g.stable_scan_hits = 1;
            // Force one quick confirmation poll on next tick even if frame fingerprint matches.
            g.last_fingerprint = 0;
        }

        let my_hand_incomplete = my_hand.iter().any(|&c| c == Card::Empty);
        if turn == 0 && (my_hand_incomplete || (!force_rescan && g.stable_scan_hits < 2)) {
            g.state_dto.esp_hint = None;
            g.state_dto.status = if my_hand_incomplete {
                "Ожидание стабилизации карт в руке...".to_owned()
            } else {
                "Подтверждение кадра...".to_owned()
            };
            return;
        }

        g.known_deck.clear();
        g.game = g
            .tracker
            .observe(board, [my_hand, opp_hand], [my_score, opp_score], turn);
        let finished = g.game.is_terminal();
        g.update_match_finished(finished, Instant::now());
        recompute_solution(&mut g);
    }

    fn maybe_execute_autoplay(&self, shared: &RwLock<Shared>) {
        let (pid, rect, focused) = {
            let s = shared.read().unwrap_or_else(|e| e.into_inner());
            match s.snapshot.as_ref() {
                Some(snap) => (
                    snap.pid,
                    snap.rect,
                    !snap.hidden && aim::game_focused(snap.pid),
                ),
                None => return,
            }
        };

        if rect[2] <= 0 || rect[3] <= 0 {
            return;
        }
        let to_screen = |nx: f32, ny: f32| -> (i32, i32) {
            let x = rect[0] + (nx * rect[2] as f32).round() as i32;
            let y = rect[1] + (ny * rect[3] as f32).round() as i32;
            (x, y)
        };

        let rematch_xy = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.mode != PortauMode::Autoplay || g.manual_override || !g.state_dto.detected {
                return;
            }
            if g.match_finished || g.game.is_terminal() {
                if !focused {
                    g.state_dto.status = "Автоигра: пауза (окно не в фокусе)".to_owned();
                    return;
                }
                let now = Instant::now();
                g.update_match_finished(true, now);
                if g.rematch_click_ready(now) {
                    g.state_dto.status = "Автоигра: поиск новой партии...".to_owned();
                    Some(g.rematch_target())
                } else {
                    return;
                }
            } else {
                None
            }
        };

        if let Some([rx, ry]) = rematch_xy {
            let (tx, ty) = to_screen(rx, ry);
            let clicked = {
                let lease_arc = global_input_lease();
                let mut lease = lease_arc.lock().unwrap_or_else(|e| e.into_inner());
                if !lease.acquire(InputLeaseOwner::UiModalOrConsole, Duration::from_secs(2)) {
                    false
                } else {
                    let _ = lease.set_cursor_pos(InputLeaseOwner::UiModalOrConsole, tx, ty);
                    std::thread::sleep(Duration::from_millis(70));
                    let ok = if self.autoplay_still_allowed(pid) {
                        let _ = lease.send_mouse_btn(
                            InputLeaseOwner::UiModalOrConsole,
                            true,
                            true,
                        );
                        std::thread::sleep(Duration::from_millis(70));
                        let _ = lease.send_mouse_btn(
                            InputLeaseOwner::UiModalOrConsole,
                            true,
                            false,
                        );
                        std::thread::sleep(Duration::from_millis(120));
                        true
                    } else {
                        false
                    };
                    lease.release(InputLeaseOwner::UiModalOrConsole);
                    ok
                }
            };
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.last_rematch_click_at = Some(Instant::now());
            if clicked {
                g.rematch_attempts = g.rematch_attempts.saturating_add(1);
                g.last_fingerprint = 0;
                g.force_rescan = true;
            }
            return;
        }

        let plan = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.mode != PortauMode::Autoplay || g.manual_override || !g.state_dto.detected {
                return;
            }
            if g.game.is_terminal() || g.game.turn != 0 {
                return;
            }
            if !focused {
                g.state_dto.status = "Автоигра: пауза (окно не в фокусе)".to_owned();
                return;
            }
            if let Some(last) = g.last_autoplay_at {
                if last.elapsed() < AUTOPLAY_COOLDOWN {
                    return;
                }
            }
            let Some(hint) = g.state_dto.esp_hint.clone() else {
                return;
            };
            let Some(best) = g.state_dto.best_move.clone() else {
                return;
            };
            g.state_dto.status = format!("Автоигра: {}", hint.label);
            (best, hint)
        };

        let (best, hint) = plan;

        let executed = {
            let lease_arc = global_input_lease();
            let mut lease = lease_arc.lock().unwrap_or_else(|e| e.into_inner());
            if !lease.acquire(InputLeaseOwner::UiModalOrConsole, Duration::from_secs(3)) {
                false
            } else {
                let ok = match best.kind {
                    PortauMoveKindDto::SwapAll => {
                        let (tx, ty) = to_screen(hint.to_x, hint.to_y);
                        let _ = lease.set_cursor_pos(InputLeaseOwner::UiModalOrConsole, tx, ty);
                        std::thread::sleep(Duration::from_millis(55));
                        if self.autoplay_still_allowed(pid) {
                            let _ = lease.send_mouse_btn(
                                InputLeaseOwner::UiModalOrConsole,
                                true,
                                true,
                            );
                            std::thread::sleep(Duration::from_millis(65));
                            let _ = lease.send_mouse_btn(
                                InputLeaseOwner::UiModalOrConsole,
                                true,
                                false,
                            );
                            std::thread::sleep(Duration::from_millis(120));
                            true
                        } else {
                            false
                        }
                    }
                    PortauMoveKindDto::Place
                    | PortauMoveKindDto::StealJoker
                    | PortauMoveKindDto::SwapOne => {
                        let before_mem = wf_mem::portau_reader::read_live_portau(pid)
                            .ok()
                            .flatten();
                        let (fx, fy) = to_screen(hint.from_x, hint.from_y);
                        let (tx, ty) = to_screen(hint.to_x, hint.to_y);
                        let _ = lease.set_cursor_pos(InputLeaseOwner::UiModalOrConsole, fx, fy);
                        std::thread::sleep(Duration::from_millis(65));
                        if !self.autoplay_still_allowed(pid) {
                            false
                        } else {
                            let _ = lease.send_mouse_btn(
                                InputLeaseOwner::UiModalOrConsole,
                                true,
                                true,
                            );
                            std::thread::sleep(Duration::from_millis(80));
                            let mut aborted = false;
                            for step in 1..=DRAG_STEPS {
                                if !self.autoplay_still_allowed(pid) {
                                    aborted = true;
                                    break;
                                }
                                let t = step as f32 / DRAG_STEPS as f32;
                                // Smoothstep curve for natural cursor velocity.
                                let s = t * t * (3.0 - 2.0 * t);
                                let ix = fx + ((tx - fx) as f32 * s).round() as i32;
                                let iy = fy + ((ty - fy) as f32 * s).round() as i32;
                                let _ = lease.set_cursor_pos(
                                    InputLeaseOwner::UiModalOrConsole,
                                    ix,
                                    iy,
                                );
                                std::thread::sleep(Duration::from_millis(14));
                            }
                            if !aborted {
                                // Let Scaleform's card lerp & drop-target highlight settle over the slot.
                                std::thread::sleep(Duration::from_millis(60));
                                let _ = lease.set_cursor_pos(
                                    InputLeaseOwner::UiModalOrConsole,
                                    tx + 2,
                                    ty,
                                );
                                std::thread::sleep(Duration::from_millis(20));
                                let _ = lease.set_cursor_pos(
                                    InputLeaseOwner::UiModalOrConsole,
                                    tx,
                                    ty,
                                );
                                std::thread::sleep(Duration::from_millis(100));
                            }
                            // Always release LMB cleanly even if aborted mid-drag.
                            let _ = lease.send_mouse_btn(
                                InputLeaseOwner::UiModalOrConsole,
                                true,
                                false,
                            );
                            std::thread::sleep(Duration::from_millis(140));
                            // If Lua VM state did not advance (e.g. sticky click-pickup kept the card
                            // attached to the cursor over the target slot), emit a drop click at (tx, ty).
                            if !aborted && self.autoplay_still_allowed(pid) {
                                let still_unchanged = before_mem.as_ref().is_some_and(|before| {
                                    wf_mem::portau_reader::read_live_portau(pid)
                                        .ok()
                                        .flatten()
                                        .is_some_and(|after| {
                                            after.my_turn == before.my_turn
                                                && after.board == before.board
                                                && after.my_hand == before.my_hand
                                                && after.my_swaps_left == before.my_swaps_left
                                                && after.deck_order.len() == before.deck_order.len()
                                        })
                                });
                                if still_unchanged {
                                    let _ = lease.set_cursor_pos(
                                        InputLeaseOwner::UiModalOrConsole,
                                        tx + 2,
                                        ty,
                                    );
                                    std::thread::sleep(Duration::from_millis(20));
                                    let _ = lease.set_cursor_pos(
                                        InputLeaseOwner::UiModalOrConsole,
                                        tx,
                                        ty,
                                    );
                                    std::thread::sleep(Duration::from_millis(45));
                                    let _ = lease.send_mouse_btn(
                                        InputLeaseOwner::UiModalOrConsole,
                                        true,
                                        true,
                                    );
                                    std::thread::sleep(Duration::from_millis(65));
                                    let _ = lease.send_mouse_btn(
                                        InputLeaseOwner::UiModalOrConsole,
                                        true,
                                        false,
                                    );
                                    std::thread::sleep(Duration::from_millis(120));
                                }
                            }
                            !aborted
                        }
                    }
                };
                lease.release(InputLeaseOwner::UiModalOrConsole);
                ok
            }
        };

        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.last_autoplay_at = Some(Instant::now());
        if executed {
            if best.kind == PortauMoveKindDto::SwapOne {
                if let Some(h) = best.hand_idx {
                    g.tracker.record_single_swap(0, h);
                }
            }
            g.last_fingerprint = 0;
            g.force_rescan = true;
        }
    }

    fn autoplay_still_allowed(&self, pid: u32) -> bool {
        let mode = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mode;
        mode == PortauMode::Autoplay && aim::game_focused(pid)
    }
}

impl PortauInner {
    fn last_error_clear(&mut self) {
        self.state_dto.last_error = None;
    }

    fn update_match_finished(&mut self, finished: bool, now: Instant) {
        if finished {
            if !self.match_finished {
                self.match_finished = true;
                self.match_finished_at = Some(now);
            }
        } else {
            self.match_finished = false;
            self.match_finished_at = None;
            self.last_rematch_click_at = None;
            self.rematch_attempts = 0;
        }
    }

    /// Selects the rematch button Y for win (with reward row) vs draw/loss (shifted up),
    /// alternating on retries so unexpected layouts still get clicked cleanly.
    fn rematch_target(&self) -> [f32; 2] {
        let prefer_win = self.game.scores[0] > self.game.scores[1];
        let use_win = prefer_win ^ (self.rematch_attempts % 2 == 1);
        if use_win {
            self.last_layout.rematch_btn
        } else {
            self.last_layout.rematch_btn_no_reward
        }
    }

    fn rematch_click_ready(&self, now: Instant) -> bool {
        if !self.match_finished {
            return false;
        }
        let Some(finished_at) = self.match_finished_at else {
            return false;
        };
        if now.saturating_duration_since(finished_at) < REMATCH_INITIAL_DELAY {
            return false;
        }
        match self.last_rematch_click_at {
            Some(last) => now.saturating_duration_since(last) >= REMATCH_RETRY_COOLDOWN,
            None => true,
        }
    }
}

fn hash_portau_scan(
    board: &[SlotState; BOARD_SLOTS],
    my_hand: &[Card; HAND_SIZE],
    opp_hand: &[Card; HAND_SIZE],
    my_score: i16,
    opp_score: i16,
    turn: u8,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    for &s in board {
        mix(match s {
            SlotState::Empty => 0,
            SlotState::Normal => 1,
            SlotState::Joker => 2,
        });
    }
    for &c in my_hand.iter().chain(opp_hand.iter()) {
        mix(match c {
            Card::Empty => 0,
            Card::Rank(r) => (r as u64) + 1,
            Card::Joker => 14,
        });
    }
    mix(my_score as u16 as u64);
    mix(opp_score as u16 as u64);
    mix(turn as u64);
    h
}

fn capture_live_frame(shared: &RwLock<Shared>) -> Result<RgbaFrame, String> {
    let pid = shared
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .snapshot
        .as_ref()
        .map(|s| s.pid);
    let win = find_warframe_window(pid)
        .ok_or_else(|| "Окно Warframe не найдено для захвата Порто".to_owned())?;
    capture_client_roi(win, NormRect::FULL).map_err(str::to_owned)
}

fn scan_frame_portau_paddle(
    frame: &RgbaFrame,
    debug_path: Option<&Path>,
) -> Result<PortauPaddleScan, String> {
    let rgb = frame.to_rgb_image()?;
    let tmp = std::env::temp_dir().join("wf_portau_scan.png");
    rgb.save(&tmp)
        .map_err(|e| format!("save temp portau png: {e}"))?;
    PaddleOcrWorker::global().scan_portau(&tmp, debug_path)
}

fn slot_to_dto(s: SlotState) -> PortauSlotDto {
    match s {
        SlotState::Empty => PortauSlotDto::Empty,
        SlotState::Normal => PortauSlotDto::Normal,
        SlotState::Joker => PortauSlotDto::Joker,
    }
}

fn dto_to_slot(s: PortauSlotDto) -> SlotState {
    match s {
        PortauSlotDto::Empty => SlotState::Empty,
        PortauSlotDto::Normal => SlotState::Normal,
        PortauSlotDto::Joker => SlotState::Joker,
    }
}

fn format_move_dto(game: &PortauState, ev: EvaluatedMove) -> PortauMoveDto {
    match ev.mv {
        PortauMove::Place { hand_idx, slot } => {
            let card = game.hands[0][hand_idx as usize];
            let slot_name = RANK_LABELS.get(slot as usize).copied().unwrap_or("?");
            let kind = if ev.is_joker_steal {
                PortauMoveKindDto::StealJoker
            } else {
                PortauMoveKindDto::Place
            };
            PortauMoveDto {
                kind,
                hand_idx: Some(hand_idx),
                slot: Some(slot),
                card_label: card.label().to_owned(),
                slot_label: slot_name.to_owned(),
                immediate_pts: ev.immediate_pts,
                expected_value: ev.expected_value,
                win_prob: ev.win_prob,
            }
        }
        PortauMove::SwapOne { hand_idx } => {
            let card = game.hands[0][hand_idx as usize];
            PortauMoveDto {
                kind: PortauMoveKindDto::SwapOne,
                hand_idx: Some(hand_idx),
                slot: None,
                card_label: card.label().to_owned(),
                slot_label: "Обмен (-1)".to_owned(),
                immediate_pts: -1,
                expected_value: ev.expected_value,
                win_prob: ev.win_prob,
            }
        }
        PortauMove::SwapAll => PortauMoveDto {
            kind: PortauMoveKindDto::SwapAll,
            hand_idx: None,
            slot: None,
            card_label: "Вся рука".to_owned(),
            slot_label: "Обмен всех".to_owned(),
            immediate_pts: 0,
            expected_value: ev.expected_value,
            win_prob: ev.win_prob,
        },
    }
}

fn build_esp_hint(layout: &PortauLayout, mv: &PortauMoveDto) -> PortauEspHintDto {
    let pct = (mv.win_prob * 100.0).round() as i32;
    let detail = format!("Шанс {pct}% · EV {:+.1}", mv.expected_value);
    match mv.kind {
        PortauMoveKindDto::Place => {
            let h = mv.hand_idx.unwrap_or(0).min(3) as usize;
            let s = mv.slot.unwrap_or(0).min(12) as usize;
            PortauEspHintDto {
                kind: mv.kind,
                from_x: layout.my_hand[h][0],
                from_y: layout.my_hand[h][1],
                to_x: layout.board_slots[s][0],
                to_y: layout.board_slots[s][1],
                label: format!("{} → {} (+{})", mv.card_label, mv.slot_label, mv.immediate_pts),
                detail,
            }
        }
        PortauMoveKindDto::StealJoker => {
            let h = mv.hand_idx.unwrap_or(0).min(3) as usize;
            let s = mv.slot.unwrap_or(0).min(12) as usize;
            PortauEspHintDto {
                kind: mv.kind,
                from_x: layout.my_hand[h][0],
                from_y: layout.my_hand[h][1],
                to_x: layout.board_slots[s][0],
                to_y: layout.board_slots[s][1],
                label: format!("Захват JOKER ({})", mv.slot_label),
                detail,
            }
        }
        PortauMoveKindDto::SwapOne => {
            let h = mv.hand_idx.unwrap_or(0).min(3) as usize;
            PortauEspHintDto {
                kind: mv.kind,
                from_x: layout.my_hand[h][0],
                from_y: layout.my_hand[h][1],
                to_x: layout.swap_one[0],
                to_y: layout.swap_one[1],
                label: format!("Обмен {} (-1)", mv.card_label),
                detail,
            }
        }
        PortauMoveKindDto::SwapAll => PortauEspHintDto {
            kind: mv.kind,
            from_x: layout.swap_all[0],
            from_y: layout.swap_all[1],
            to_x: layout.swap_all[0],
            to_y: layout.swap_all[1],
            label: "Обмен всех карт (0)".to_owned(),
            detail,
        },
    }
}

fn format_forecast_step_dto(step: ForecastStep) -> PortauForecastStepDto {
    let (kind, card_label, slot_label) = match step.mv {
        PortauMove::Place { slot, .. } => {
            let slot_name = RANK_LABELS.get(slot as usize).copied().unwrap_or("?");
            let kind = if step.is_joker_steal {
                PortauMoveKindDto::StealJoker
            } else {
                PortauMoveKindDto::Place
            };
            (kind, step.card.label().to_owned(), slot_name.to_owned())
        }
        PortauMove::SwapOne { .. } => (
            PortauMoveKindDto::SwapOne,
            step.card.label().to_owned(),
            "Обмен (-1)".to_owned(),
        ),
        PortauMove::SwapAll => (
            PortauMoveKindDto::SwapAll,
            "Вся рука".to_owned(),
            "Обмен всех".to_owned(),
        ),
    };
    PortauForecastStepDto {
        my_turn: step.actor == 0,
        kind,
        card_label,
        slot_label,
        immediate_pts: step.immediate_pts,
        score_after: step.score_after,
    }
}

fn recompute_solution(g: &mut PortauInner) {
    let mut board_dto = [PortauSlotDto::Empty; BOARD_SLOTS];
    for i in 0..BOARD_SLOTS {
        board_dto[i] = slot_to_dto(g.game.board[i]);
    }
    let my_hand = std::array::from_fn(|i| g.game.hands[0][i].label().to_owned());
    let opp_hand = std::array::from_fn(|i| g.game.hands[1][i].label().to_owned());

    g.state_dto.mode = g.mode;
    g.state_dto.board = board_dto;
    g.state_dto.my_hand = my_hand;
    g.state_dto.opp_hand = opp_hand;
    g.state_dto.my_score = g.game.scores[0];
    g.state_dto.opp_score = g.game.scores[1];
    g.state_dto.my_turn = g.game.turn == 0;
    g.state_dto.my_swaps_left = g.game.swaps_left[0];
    g.state_dto.opp_swaps_left = g.game.swaps_left[1];
    g.state_dto.deck_remaining = g.game.deck_total();

    if g.game.is_terminal() {
        g.state_dto.best_move = None;
        g.state_dto.ranked_moves.clear();
        g.state_dto.forecast.clear();
        g.state_dto.esp_hint = None;
        g.state_dto.status = if g.game.scores[0] > g.game.scores[1] {
            format!("Победа ({} : {})", g.game.scores[0], g.game.scores[1])
        } else if g.game.scores[0] < g.game.scores[1] {
            format!("Поражение ({} : {})", g.game.scores[0], g.game.scores[1])
        } else {
            format!("Ничья ({} : {})", g.game.scores[0], g.game.scores[1])
        };
        return;
    }

    if g.game.turn != 0 {
        g.state_dto.best_move = None;
        g.state_dto.ranked_moves.clear();
        g.state_dto.forecast.clear();
        g.state_dto.esp_hint = None;
        g.state_dto.status = "Ход соперника — ожидание...".to_owned();
        return;
    }

    let search = solve_with_known_deck(&g.game, SolverConfig::default(), &g.known_deck);
    let ranked: Vec<PortauMoveDto> = search
        .ranked_moves
        .iter()
        .take(1)
        .map(|&ev| format_move_dto(&g.game, ev))
        .collect();
    let forecast: Vec<PortauForecastStepDto> = search
        .forecast
        .into_iter()
        .map(format_forecast_step_dto)
        .collect();
    let best = ranked.first().cloned();
    let hint = best.as_ref().map(|b| build_esp_hint(&g.last_layout, b));

    g.state_dto.depth_reached = search.depth_reached;
    g.state_dto.nodes_searched = search.nodes_searched;
    g.state_dto.solve_ms = search.elapsed_ms;
    g.state_dto.best_move = best.clone();
    g.state_dto.ranked_moves = ranked;
    g.state_dto.forecast = forecast;
    g.state_dto.esp_hint = if g.mode == PortauMode::Off { None } else { hint };
    g.state_dto.status = match best {
        Some(ref b) => format!(
            "Ваш ход: {} → {} ({:+})",
            b.card_label, b.slot_label, b.immediate_pts
        ),
        None => "Нет доступных ходов".to_owned(),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rematch_click_respects_initial_delay_cooldown_and_reset() {
        let mut inner = PortauInner::default();
        let t0 = Instant::now();
        assert!(!inner.rematch_click_ready(t0));

        // Transitioning to finished starts the initial delay timer; repeated calls do not reset it.
        inner.update_match_finished(true, t0);
        inner.update_match_finished(true, t0 + Duration::from_secs(1));
        assert!(!inner.rematch_click_ready(t0 + Duration::from_millis(1800)));
        assert!(inner.rematch_click_ready(t0 + REMATCH_INITIAL_DELAY));

        // Win targets lower button (reward row present); draw/loss targets upper button;
        // retries alternate between both Y positions.
        inner.game.scores = [32, 17];
        assert_eq!(inner.rematch_target(), inner.last_layout.rematch_btn);
        inner.game.scores = [25, 25];
        assert_eq!(inner.rematch_target(), inner.last_layout.rematch_btn_no_reward);
        inner.rematch_attempts = 1;
        assert_eq!(inner.rematch_target(), inner.last_layout.rematch_btn);

        // After clicking, enforce retry cooldown until next match starts.
        let t_click = t0 + REMATCH_INITIAL_DELAY;
        inner.last_rematch_click_at = Some(t_click);
        assert!(!inner.rematch_click_ready(t_click + Duration::from_millis(1000)));
        assert!(inner.rematch_click_ready(t_click + REMATCH_RETRY_COOLDOWN));

        // Starting a fresh match clears all rematch state.
        inner.update_match_finished(false, t_click + Duration::from_secs(5));
        assert_eq!(inner.rematch_attempts, 0);
        assert!(!inner.rematch_click_ready(t_click + Duration::from_secs(10)));
    }
}

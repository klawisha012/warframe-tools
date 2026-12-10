//! Pure-core deterministic rules engine and Expectiminimax solver for Warframe's **Portau**
//! ("Порто") 2-player card minigame (ADR-0032).
//!
//! Zero OS/UI/FS dependencies — fully testable and benchmarkable in isolation.

use std::time::Instant;

pub const BOARD_SLOTS: usize = 13;
pub const HAND_SIZE: usize = 4;
pub const NUM_RANKS: usize = 13;
pub const DECK_BUCKETS: usize = 14; // 0..12 = A..K, 13 = Joker
pub const COPIES_PER_BUCKET: u8 = 4;
pub const MAX_SWAPS_PER_MATCH: u8 = 4;
pub const JOKER_BUCKET: usize = 13;

pub const RANK_LABELS: [&str; NUM_RANKS] = [
    "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
];

/// Card stored in a player's hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Card {
    #[default]
    Empty,
    /// Rank index `0..=12` (`A..=K`).
    Rank(u8),
    Joker,
}

impl Card {
    #[inline]
    pub fn bucket(self) -> Option<usize> {
        match self {
            Card::Empty => None,
            Card::Rank(r) if (r as usize) < NUM_RANKS => Some(r as usize),
            Card::Joker => Some(JOKER_BUCKET),
            Card::Rank(_) => None,
        }
    }

    #[inline]
    pub fn from_bucket(b: usize) -> Self {
        if b < NUM_RANKS {
            Card::Rank(b as u8)
        } else if b == JOKER_BUCKET {
            Card::Joker
        } else {
            Card::Empty
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Card::Empty => "—",
            Card::Rank(r) if (r as usize) < NUM_RANKS => RANK_LABELS[r as usize],
            Card::Joker => "JOKER",
            Card::Rank(_) => "?",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let t = raw.trim().to_ascii_uppercase();
        match t.as_str() {
            "" | "-" | "—" | "NONE" | "EMPTY" => Some(Card::Empty),
            "JOKER" | "JK" | "W" | "WILD" => Some(Card::Joker),
            "A" | "1" | "ACE" | "Т" | "ТУЗ" => Some(Card::Rank(0)),
            "2" => Some(Card::Rank(1)),
            "3" => Some(Card::Rank(2)),
            "4" => Some(Card::Rank(3)),
            "5" => Some(Card::Rank(4)),
            "6" => Some(Card::Rank(5)),
            "7" => Some(Card::Rank(6)),
            "8" => Some(Card::Rank(7)),
            "9" => Some(Card::Rank(8)),
            "10" => Some(Card::Rank(9)),
            "J" | "JACK" | "В" | "ВАЛЕТ" => Some(Card::Rank(10)),
            "Q" | "QUEEN" | "Д" | "ДАМА" => Some(Card::Rank(11)),
            "K" | "KING" | "К" | "КОРОЛЬ" => Some(Card::Rank(12)),
            _ => None,
        }
    }
}

/// Occupancy of one of the 13 ordered board slots (`A..=K`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SlotState {
    #[default]
    Empty,
    /// Occupied by its natural matching rank card.
    Normal,
    /// Occupied by a wild Joker (can be stolen by playing the slot's natural rank).
    Joker,
}

/// Legal player action on their turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortauMove {
    /// Place `hand[hand_idx]` onto board `slot` (`0..=12`), either onto an empty slot
    /// or onto a Joker slot to steal it.
    Place { hand_idx: u8, slot: u8 },
    /// Spend 1 point (max 4/match, requires score >= 1, card not freshly swapped this turn)
    /// to discard `hand[hand_idx]` and draw a new card; does NOT consume the turn.
    SwapOne { hand_idx: u8 },
    /// Discard all 4 cards and draw 4 fresh cards for 0 points; consumes the turn.
    SwapAll,
}

/// Complete observable + deck-counting game state for Portau.
/// Player `0` is always the solver ("us"), player `1` is the opponent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortauState {
    pub board: [SlotState; BOARD_SLOTS],
    pub hands: [[Card; HAND_SIZE]; 2],
    pub scores: [i16; 2],
    pub swaps_left: [u8; 2],
    /// Bitmask of hand indices freshly drawn via `SwapOne` on the current turn.
    pub fresh_mask: [u8; 2],
    /// Remaining unseen counts in deck: `0..12` = `A..K`, `13` = `Joker`.
    pub deck: [u8; DECK_BUCKETS],
    /// Active player (`0` = us, `1` = opponent).
    pub turn: u8,
}

impl Default for PortauState {
    fn default() -> Self {
        Self {
            board: [SlotState::Empty; BOARD_SLOTS],
            hands: [[Card::Empty; HAND_SIZE]; 2],
            scores: [0, 0],
            swaps_left: [MAX_SWAPS_PER_MATCH, MAX_SWAPS_PER_MATCH],
            fresh_mask: [0, 0],
            deck: [COPIES_PER_BUCKET; DECK_BUCKETS],
            turn: 0,
        }
    }
}

/// Score awarded for placing a card onto an **empty** `slot` (`0..=12`).
///
/// - `+2`: not between two occupied slots (open on at least one side).
/// - `+4`: between two nearest occupied slots at unequal distances.
/// - `+7`: strictly equidistant from the nearest occupied slots on both sides.
#[inline]
pub fn score_placement(board: &[SlotState; BOARD_SLOTS], slot: usize) -> i16 {
    let mut left = None;
    let mut i = slot;
    while i > 0 {
        i -= 1;
        if board[i] != SlotState::Empty {
            left = Some(i);
            break;
        }
    }
    let mut right = None;
    let mut j = slot + 1;
    while j < BOARD_SLOTS {
        if board[j] != SlotState::Empty {
            right = Some(j);
            break;
        }
        j += 1;
    }
    match (left, right) {
        (Some(l), Some(r)) => {
            if slot - l == r - slot {
                7
            } else {
                4
            }
        }
        _ => 2,
    }
}

/// Infers remaining unseen deck counts from the currently visible board and hands
/// (upper bound when exact discard history is unavailable).
pub fn infer_remaining_deck(
    board: &[SlotState; BOARD_SLOTS],
    hands: &[[Card; HAND_SIZE]; 2],
) -> [u8; DECK_BUCKETS] {
    let mut deck = [COPIES_PER_BUCKET; DECK_BUCKETS];
    for (idx, &slot) in board.iter().enumerate() {
        match slot {
            SlotState::Empty => {}
            SlotState::Normal => deck[idx] = deck[idx].saturating_sub(1),
            SlotState::Joker => deck[JOKER_BUCKET] = deck[JOKER_BUCKET].saturating_sub(1),
        }
    }
    for hand in hands {
        for &c in hand {
            if let Some(b) = c.bucket() {
                deck[b] = deck[b].saturating_sub(1);
            }
        }
    }
    deck
}

impl PortauState {
    #[inline]
    pub fn empty_slots(&self) -> usize {
        self.board.iter().filter(|&&s| s == SlotState::Empty).count()
    }

    #[inline]
    pub fn is_terminal(&self) -> bool {
        self.empty_slots() == 0
    }

    #[inline]
    pub fn deck_total(&self) -> u16 {
        self.deck.iter().map(|&c| c as u16).sum()
    }

    #[inline]
    pub fn is_joker_steal(&self, mv: PortauMove) -> bool {
        match mv {
            PortauMove::Place { hand_idx, slot } => {
                let p = self.turn as usize;
                let s = slot as usize;
                matches!(self.hands[p][hand_idx as usize], Card::Rank(r) if r as usize == s)
                    && self.board[s] == SlotState::Joker
            }
            _ => false,
        }
    }

    /// Immediate points delta for `mv` (before any future draws or opponent replies).
    pub fn immediate_points(&self, mv: PortauMove) -> i16 {
        match mv {
            PortauMove::Place { hand_idx, slot } => {
                let p = self.turn as usize;
                let s = slot as usize;
                match (self.hands[p][hand_idx as usize], self.board[s]) {
                    (Card::Rank(r), SlotState::Empty) if r as usize == s => {
                        score_placement(&self.board, s)
                    }
                    (Card::Rank(r), SlotState::Joker) if r as usize == s => 0,
                    (Card::Joker, SlotState::Empty) => score_placement(&self.board, s),
                    _ => 0,
                }
            }
            PortauMove::SwapOne { .. } => -1,
            PortauMove::SwapAll => 0,
        }
    }

    /// Lists deduplicated legal moves for the active player.
    pub fn legal_moves(&self, include_swaps: bool) -> Vec<PortauMove> {
        let mut out = Vec::with_capacity(20);
        if self.is_terminal() {
            return out;
        }
        let p = self.turn as usize;
        let hand = &self.hands[p];

        let mut seen_rank = [false; NUM_RANKS];
        let mut seen_joker = false;

        for (h_idx, &card) in hand.iter().enumerate() {
            match card {
                Card::Empty => {}
                Card::Rank(r) if (r as usize) < NUM_RANKS => {
                    let ru = r as usize;
                    if !seen_rank[ru] {
                        seen_rank[ru] = true;
                        if matches!(self.board[ru], SlotState::Empty | SlotState::Joker) {
                            out.push(PortauMove::Place {
                                hand_idx: h_idx as u8,
                                slot: r,
                            });
                        }
                    }
                }
                Card::Joker => {
                    if !seen_joker {
                        seen_joker = true;
                        for (s, &st) in self.board.iter().enumerate() {
                            if st == SlotState::Empty {
                                out.push(PortauMove::Place {
                                    hand_idx: h_idx as u8,
                                    slot: s as u8,
                                });
                            }
                        }
                    }
                }
                Card::Rank(_) => {}
            }
        }

        let has_placement = !out.is_empty();

        let deck_has_cards = self.deck_total() > 0;
        if include_swaps && self.swaps_left[p] > 0 && self.scores[p] >= 1 && deck_has_cards {
            let mut seen_swap_bucket = [false; DECK_BUCKETS];
            for (h_idx, &card) in hand.iter().enumerate() {
                if (self.fresh_mask[p] & (1 << h_idx)) != 0 {
                    continue;
                }
                if let Some(b) = card.bucket() {
                    if !seen_swap_bucket[b] {
                        seen_swap_bucket[b] = true;
                        out.push(PortauMove::SwapOne {
                            hand_idx: h_idx as u8,
                        });
                    }
                }
            }
        }

        // In Warframe Portau, "ХОД: ОБМЕН ВСЕХ КАРТ" is only enabled when no legal placement exists.
        if !has_placement {
            out.push(PortauMove::SwapAll);
        }

        out
    }

    /// Applies a `Place` move with an explicit replacement `drawn` card (ignored for Joker steal,
    /// which puts `Card::Joker` into `hand[hand_idx]` without touching the deck).
    pub fn apply_place(&self, hand_idx: u8, slot: u8, drawn: Option<Card>) -> Self {
        let mut next = *self;
        let p = self.turn as usize;
        let h = hand_idx as usize;
        let s = slot as usize;
        let card = self.hands[p][h];

        match (card, self.board[s]) {
            (Card::Rank(r), SlotState::Joker) if r as usize == s => {
                // Capture Joker: 0 points, Joker replaces played card, no deck draw.
                next.board[s] = SlotState::Normal;
                next.hands[p][h] = Card::Joker;
            }
            (Card::Rank(r), SlotState::Empty) if r as usize == s => {
                next.scores[p] += score_placement(&self.board, s);
                next.board[s] = SlotState::Normal;
                next.hands[p][h] = draw_specific(&mut next.deck, drawn);
            }
            (Card::Joker, SlotState::Empty) => {
                next.scores[p] += score_placement(&self.board, s);
                next.board[s] = SlotState::Joker;
                next.hands[p][h] = draw_specific(&mut next.deck, drawn);
            }
            _ => {}
        }

        next.fresh_mask[p] = 0;
        next.turn = 1 - self.turn;
        next
    }

    /// Applies `SwapOne` with an explicit `drawn` card. Turn does NOT change.
    pub fn apply_swap_one(&self, hand_idx: u8, drawn: Option<Card>) -> Self {
        let mut next = *self;
        let p = self.turn as usize;
        let h = hand_idx as usize;
        next.scores[p] -= 1;
        next.swaps_left[p] = next.swaps_left[p].saturating_sub(1);
        next.hands[p][h] = draw_specific(&mut next.deck, drawn);
        next.fresh_mask[p] |= 1 << h;
        next
    }

    /// Applies `SwapAll` with 4 explicit replacement cards. Turn switches.
    pub fn apply_swap_all(&self, drawn: [Card; HAND_SIZE]) -> Self {
        let mut next = *self;
        let p = self.turn as usize;
        for h in 0..HAND_SIZE {
            next.hands[p][h] = draw_specific(&mut next.deck, Some(drawn[h]));
        }
        next.fresh_mask[p] = 0;
        next.turn = 1 - self.turn;
        next
    }

    /// Compact canonical hash for transposition table (hand order and dead cards normalized;
    /// `depth` is stored in `TtEntry` so iterative deepening reuses TT move ordering and deeper bounds).
    fn hash_key(&self, swap_chain: u8, min_swap_idx: u8, deck_pos: usize) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let mut board_bits: u32 = 0;
        for (i, &s) in self.board.iter().enumerate() {
            let bits = match s {
                SlotState::Empty => 0u32,
                SlotState::Normal => 1u32,
                SlotState::Joker => 2u32,
            };
            board_bits |= bits << (i * 2);
        }
        mix(&mut h, board_bits as u64);

        for p in 0..2 {
            let mut hand = [0u8; HAND_SIZE];
            for i in 0..HAND_SIZE {
                let fresh_bit = if (self.fresh_mask[p] & (1 << i)) != 0 { 0x80u8 } else { 0 };
                let tag = match self.hands[p][i] {
                    Card::Empty => 0,
                    // All dead ranks (`board[r] == Normal`) are strategically identical.
                    Card::Rank(r) if (r as usize) < NUM_RANKS && self.board[r as usize] == SlotState::Normal => 15,
                    Card::Rank(r) => r + 1,
                    Card::Joker => 14,
                };
                hand[i] = tag | fresh_bit;
            }
            hand.sort_unstable();
            let packed = u32::from_le_bytes(hand) as u64;
            mix(&mut h, packed);
        }
        let diff = (self.scores[0] - self.scores[1]) as u16 as u64;
        let cap0 = self.scores[0].clamp(0, self.swaps_left[0] as i16) as u64;
        let cap1 = self.scores[1].clamp(0, self.swaps_left[1] as i16) as u64;
        let meta = (diff << 40)
            | ((self.swaps_left[0] as u64) << 32)
            | ((self.swaps_left[1] as u64) << 24)
            | (cap0 << 18)
            | (cap1 << 12)
            | ((self.turn as u64) << 8)
            | (((min_swap_idx as u64) & 0x07) << 4)
            | (swap_chain as u64 & 0x0f);
        mix(&mut h, meta);
        mix(&mut h, deck_pos as u64);
        h
    }
}

#[inline]
fn draw_specific(deck: &mut [u8; DECK_BUCKETS], drawn: Option<Card>) -> Card {
    match drawn {
        Some(c) => {
            if let Some(b) = c.bucket() {
                if deck[b] > 0 {
                    deck[b] -= 1;
                }
            }
            c
        }
        None => Card::Empty,
    }
}

/// Evaluation breakdown for a candidate move returned to the overlay / autopilot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvaluatedMove {
    pub mv: PortauMove,
    /// Immediate points delta (`+7`, `+4`, `+2`, `0` steal/swap-all, `-1` swap-one).
    pub immediate_pts: i16,
    /// Expected score differential / win-oriented value from player 0's perspective.
    pub expected_value: f32,
    /// Estimated win probability in `[0.0, 1.0]`.
    pub win_prob: f32,
    pub is_joker_steal: bool,
}

/// Predicted step in the solver's Principal Variation (multi-move lookahead).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForecastStep {
    /// Player making this move (`0` = us, `1` = opponent).
    pub actor: u8,
    pub mv: PortauMove,
    pub card: Card,
    pub immediate_pts: i16,
    pub is_joker_steal: bool,
    pub score_after: [i16; 2],
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub best_move: Option<EvaluatedMove>,
    /// Ranked candidate moves (highest `expected_value` first, up to top-N).
    pub ranked_moves: Vec<EvaluatedMove>,
    /// Predicted optimal line for the next several plies over visible hands.
    pub forecast: Vec<ForecastStep>,
    pub depth_reached: u8,
    pub nodes_searched: u64,
    pub elapsed_ms: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct SolverConfig {
    /// Soft wall-clock budget in milliseconds (`0` = node budget only, deterministic).
    pub time_budget_ms: u64,
    /// Maximum iterative deepening plies (1..=10).
    pub max_depth: u8,
    /// Hard cap on search nodes.
    pub max_nodes: u64,
    /// Monte Carlo samples for evaluating `SwapAll` at root.
    pub swap_all_samples: usize,
    /// Allow single-card swaps inside search.
    pub allow_swap_one_in_search: bool,
}

impl Default for SolverConfig {
    fn default() -> Self {
        Self {
            time_budget_ms: 300,
            max_depth: 8,
            max_nodes: 600_000,
            swap_all_samples: 32,
            allow_swap_one_in_search: true,
        }
    }
}

const TT_MAX_SIZE: usize = 1 << 18;
const MAX_PLY: usize = 32;

/// Compact 1-byte canonical move tag (hand-order independent so TT/killers hit across hand permutations):
/// `0` = none, `1..=13` = Place natural rank `slot`, `14..=26` = Place Joker on `slot`,
/// `27..=39` = SwapOne live rank `r`, `40` = SwapOne dead/duplicate card, `41` = SwapAll.
#[inline]
fn encode_canon_move(state: &PortauState, mv: PortauMove) -> u8 {
    let p = state.turn as usize;
    match mv {
        PortauMove::Place { hand_idx, slot } => match state.hands[p][hand_idx as usize] {
            Card::Joker => 14 + slot,
            _ => 1 + slot,
        },
        PortauMove::SwapOne { hand_idx } => match state.hands[p][hand_idx as usize] {
            Card::Rank(r) if (r as usize) < NUM_RANKS && state.board[r as usize] != SlotState::Normal => {
                27 + r
            }
            _ => 40,
        },
        PortauMove::SwapAll => 41,
    }
}

#[derive(Clone, Copy, Default)]
struct TtEntry {
    key: u64,
    value: f32,
    best_move: u8,
    depth: u8,
    bound: u8, // 0 = empty, 1 = exact, 2 = lower, 3 = upper
}

struct SearchCtx<'a> {
    tt: Vec<TtEntry>,
    tt_mask: usize,
    killers: [[u8; 2]; MAX_PLY],
    known_deck: &'a [Card],
    start: Instant,
    time_budget_ms: u64,
    max_nodes: u64,
    nodes: u64,
    aborted: bool,
    hit_leaf: bool,
}

impl<'a> SearchCtx<'a> {
    fn new(cfg: SolverConfig, known_deck: &'a [Card]) -> Self {
        let tt_size = (cfg.max_nodes.next_power_of_two() as usize).clamp(1 << 13, TT_MAX_SIZE);
        Self {
            tt: vec![TtEntry::default(); tt_size],
            tt_mask: tt_size - 1,
            killers: [[0; 2]; MAX_PLY],
            known_deck,
            start: Instant::now(),
            time_budget_ms: cfg.time_budget_ms,
            max_nodes: cfg.max_nodes,
            nodes: 0,
            aborted: false,
            hit_leaf: false,
        }
    }

    #[inline]
    fn record_killer(&mut self, ply: usize, code: u8) {
        if code != 0 && ply < MAX_PLY && self.killers[ply][0] != code {
            self.killers[ply][1] = self.killers[ply][0];
            self.killers[ply][0] = code;
        }
    }

    #[inline]
    fn tick_node(&mut self) -> bool {
        self.nodes += 1;
        if self.nodes >= self.max_nodes {
            self.aborted = true;
            return true;
        }
        if self.time_budget_ms > 0 && (self.nodes & 511) == 0 {
            if self.start.elapsed().as_millis() as u64 >= self.time_budget_ms {
                self.aborted = true;
                return true;
            }
        }
        false
    }
}

/// Terminal utility from player 0's perspective: prioritizes winning over risky point padding.
#[inline]
fn terminal_utility(scores: [i16; 2]) -> f32 {
    let diff = (scores[0] - scores[1]) as f32;
    if diff > 0.0 {
        100.0 + 0.5 * diff
    } else if diff < 0.0 {
        -100.0 + 0.5 * diff
    } else {
        0.0
    }
}

#[inline]
fn utility_to_win_prob(u: f32) -> f32 {
    // Utility maps [-100..+100] roughly to [0..1] via smooth sigmoid.
    let z = (u / 42.0).clamp(-10.0, 10.0);
    1.0 / (1.0 + (-z).exp())
}

/// Fast, domain-deep static evaluation from player 0's perspective, mapped to win-oriented utility.
pub fn evaluate_state(state: &PortauState) -> f32 {
    let empty = state.empty_slots();
    if empty == 0 {
        return terminal_utility(state.scores);
    }
    let adv = evaluate_state_adv(state, empty);
    let scale = 3.2 + 1.15 * empty as f32;
    100.0 * (adv / scale).tanh() + 0.5 * adv
}

/// Raw expected point advantage from player 0's perspective (non-terminal states, `empty > 0`).
fn evaluate_state_adv(state: &PortauState, empty: usize) -> f32 {
    let mut adv = (state.scores[0] - state.scores[1]) as f32;

    // Precompute placement score for every currently empty slot.
    let mut slot_pts = [0i16; BOARD_SLOTS];
    let mut best_empty_pts = 0i16;
    for s in 0..BOARD_SLOTS {
        if state.board[s] == SlotState::Empty {
            let p = score_placement(&state.board, s);
            slot_pts[s] = p;
            if p > best_empty_pts {
                best_empty_pts = p;
            }
        }
    }

    // Exact parity tempo: when `empty` is odd, active player gets 1 extra placement turn!
    let parity_bonus = if empty % 2 == 1 {
        if empty == 1 {
            best_empty_pts as f32
        } else {
            3.85
        }
    } else {
        0.70
    };
    adv += if state.turn == 0 {
        parity_bonus
    } else {
        -parity_bonus
    };

    // Evaluate both visible hands: Jokers, 7-pt golden midpoints, playable cards, dead cards, steals.
    let mut has_rank = [[false; NUM_RANKS]; 2];
    let mut hand_val = [0.0f32; 2];
    let empty_f = empty as f32;
    // Jokers are high-leverage +7 finishers: preserve them for +7 (or +4 only when forced).
    let joker_scale = if empty >= 3 {
        5.3
    } else if empty == 2 {
        4.6
    } else {
        (best_empty_pts as f32).max(2.0)
    };

    for p in 0..2 {
        let mut playable_count = 0u8;
        let mut dead_count = 0u8;
        let mut jokers = 0u8;
        let mut best_hand_pts = 0i16;

        for &c in &state.hands[p] {
            match c {
                Card::Empty => {}
                Card::Joker => {
                    jokers += 1;
                    playable_count += 1;
                    if best_empty_pts > best_hand_pts {
                        best_hand_pts = best_empty_pts;
                    }
                    // Diminishing marginal value for 2nd/3rd Joker when few slots remain.
                    let mult = if jokers == 1 {
                        1.0
                    } else if empty >= 3 {
                        0.82
                    } else {
                        0.45
                    };
                    hand_val[p] += joker_scale * mult;
                }
                Card::Rank(r) if (r as usize) < NUM_RANKS => {
                    let ru = r as usize;
                    let dup = has_rank[p][ru];
                    has_rank[p][ru] = true;
                    match state.board[ru] {
                        SlotState::Empty => {
                            if !dup {
                                playable_count += 1;
                                let pts = slot_pts[ru];
                                if pts > best_hand_pts {
                                    best_hand_pts = pts;
                                }
                                hand_val[p] += match pts {
                                    7 => {
                                        if state.turn as usize == p {
                                            2.65
                                        } else {
                                            1.85
                                        }
                                    }
                                    4 => 0.70,
                                    _ => 0.25,
                                };
                            } else {
                                // Duplicate rank in hand becomes dead immediately after first is played.
                                dead_count += 1;
                                hand_val[p] -= 0.55;
                            }
                        }
                        SlotState::Joker => {
                            if !dup {
                                // Stealing a Joker yields 0 pts and flips parity: strong early/mid, weak late.
                                let steal_v = if empty >= 5 {
                                    2.35
                                } else if empty >= 3 {
                                    1.25
                                } else {
                                    -0.25
                                };
                                hand_val[p] += steal_v;
                                playable_count += 1;
                            } else {
                                dead_count += 1;
                                hand_val[p] -= 0.55;
                            }
                        }
                        SlotState::Normal => {
                            dead_count += 1;
                            hand_val[p] -= 0.70;
                        }
                    }
                }
                Card::Rank(_) => {}
            }
        }

        // Severe penalty if a player has zero playable cards (forced SwapAll = loses turn + parity).
        if playable_count == 0 {
            hand_val[p] -= if empty % 2 == 1 { 3.5 } else { 2.2 };
        }

        // Immediate top-play strength when it is this player's turn.
        if state.turn as usize == p && best_hand_pts > 0 {
            hand_val[p] += (best_hand_pts as f32 - 3.5) * 0.28;
        }

        // Swap optionality is worth more when holding dead cards and early/mid game.
        if state.swaps_left[p] > 0 && state.scores[p] >= 1 {
            let opt = (state.swaps_left[p] as f32).min(empty_f) * 0.24;
            let dead_relief = (dead_count as f32).min(state.swaps_left[p] as f32) * 0.25;
            hand_val[p] += opt + dead_relief;
        }
    }

    // 2-step equidistant synergy: if player holds two empty ranks whose midpoint is also empty & held!
    if empty >= 2 {
        for p in 0..2 {
            let mut synergy = 0.0f32;
            for mid in 1..(BOARD_SLOTS - 1) {
                if state.board[mid] != SlotState::Empty || !has_rank[p][mid] {
                    continue;
                }
                // Check if mid is NOT yet 7-pt, but placing one neighbor would make it 7-pt!
                if slot_pts[mid] < 7 {
                    let max_d = mid.min(BOARD_SLOTS - 1 - mid);
                    for d in 1..=max_d {
                        let l = mid - d;
                        let r = mid + d;
                        // Ensure no occupied slot strictly inside (l, r).
                        let inner_clear = ((l + 1)..r).all(|k| state.board[k] == SlotState::Empty);
                        if !inner_clear {
                            break;
                        }
                        let l_occ = state.board[l] != SlotState::Empty;
                        let r_occ = state.board[r] != SlotState::Empty;
                        if (l_occ && !r_occ && has_rank[p][r])
                            || (r_occ && !l_occ && has_rank[p][l])
                        {
                            synergy += 0.55;
                            break;
                        }
                    }
                }
            }
            hand_val[p] += synergy.min(1.65);
        }
    }

    adv + hand_val[0] - hand_val[1]
}

/// Groups remaining unseen deck into distinct strategically-unique buckets.
/// All dead ranks (`board[r] == Normal`) are merged into ONE bucket to slash branching!
fn compressed_draw_buckets(state: &PortauState) -> Vec<(Card, u16)> {
    let mut out = Vec::with_capacity(DECK_BUCKETS);
    let mut dead_weight: u16 = 0;
    let mut dead_rep: Option<u8> = None;

    for r in 0..NUM_RANKS {
        let cnt = state.deck[r] as u16;
        if cnt == 0 {
            continue;
        }
        if state.board[r] == SlotState::Normal {
            dead_weight += cnt;
            if dead_rep.is_none() {
                dead_rep = Some(r as u8);
            }
        } else {
            out.push((Card::Rank(r as u8), cnt));
        }
    }
    if state.deck[JOKER_BUCKET] > 0 {
        out.push((Card::Joker, state.deck[JOKER_BUCKET] as u16));
    }
    if let (Some(dr), true) = (dead_rep, dead_weight > 0) {
        out.push((Card::Rank(dr), dead_weight));
    }
    out
}

/// Computes expected value of a single unknown replacement card without branching inside deep search.
/// Keeps deep plies blazing fast while preserving deck-composition awareness (Jokers / 7-pt draws left!).
fn expected_unknown_draw_bonus(state: &PortauState, for_player: usize) -> f32 {
    let total = state.deck_total();
    if total == 0 {
        return 0.0;
    }
    let empty = state.empty_slots();
    if empty == 0 {
        return 0.0;
    }
    let mut sum = 0.0f32;
    for r in 0..NUM_RANKS {
        let cnt = state.deck[r] as f32;
        if cnt == 0.0 {
            continue;
        }
        let v = match state.board[r] {
            SlotState::Empty => match score_placement(&state.board, r) {
                7 => 2.1,
                4 => 0.7,
                _ => 0.25,
            },
            SlotState::Joker => {
                if empty >= 4 {
                    1.1
                } else {
                    0.1
                }
            }
            SlotState::Normal => -0.65,
        };
        sum += cnt * v;
    }
    if state.deck[JOKER_BUCKET] > 0 {
        let jv = if empty >= 3 { 5.3 } else if empty == 2 { 4.6 } else { 3.5 };
        sum += state.deck[JOKER_BUCKET] as f32 * jv;
    }
    let avg_pts = sum / (total as f32);
    // Convert average card quality delta into utility scale.
    let scale = 3.2 + 1.15 * empty as f32;
    let sign = if for_player == 0 { 1.0 } else { -1.0 };
    sign * avg_pts * (0.5 + 32.0 / scale)
}

/// Prunes dominated `SwapOne` moves when the deck order is known:
/// - Never discard a Joker.
/// - Dead cards (`board[r] == Normal`) and duplicate live ranks are strictly expendable: keep at most one.
/// - When a non-fresh expendable card is available to discard, never discard a unique live card instead.
/// - `min_swap_idx` breaks swap-chain permutation symmetry (`Swap(a)->Swap(b)` == `Swap(b)->Swap(a)`).
/// - When `dead_only` is true (non-clairvoyant opponent model), never swap a unique live card.
fn prune_known_swaps(
    state: &PortauState,
    moves: &mut Vec<PortauMove>,
    min_swap_idx: u8,
    dead_only: bool,
) {
    let p = state.turn as usize;
    let mut rank_counts = [0u8; NUM_RANKS];
    for &c in &state.hands[p] {
        if let Card::Rank(r) = c {
            if (r as usize) < NUM_RANKS {
                rank_counts[r as usize] += 1;
            }
        }
    }
    let is_expendable = |c: Card| {
        matches!(
            c,
            Card::Rank(r)
                if (r as usize) < NUM_RANKS
                    && (state.board[r as usize] == SlotState::Normal || rank_counts[r as usize] >= 2)
        )
    };
    let mut first_expendable: Option<u8> = None;
    for &m in moves.iter() {
        if let PortauMove::SwapOne { hand_idx } = m {
            if hand_idx >= min_swap_idx && is_expendable(state.hands[p][hand_idx as usize]) {
                first_expendable = Some(hand_idx);
                break;
            }
        }
    }
    moves.retain(|&m| match m {
        PortauMove::SwapOne { hand_idx } => {
            if hand_idx < min_swap_idx {
                return false;
            }
            let c = state.hands[p][hand_idx as usize];
            if c == Card::Joker {
                return false;
            }
            if let Some(exp_h) = first_expendable {
                hand_idx == exp_h
            } else {
                !dead_only
            }
        }
        _ => true,
    });
}

/// Orders moves for maximal Alpha-Beta cutoffs.
fn order_moves(state: &PortauState, moves: &mut [PortauMove]) {
    order_moves_with_hints(state, moves, None, 0, [0, 0]);
}

fn order_moves_with_hints(
    state: &PortauState,
    moves: &mut [PortauMove],
    next_draw: Option<Card>,
    tt_code: u8,
    killers: [u8; 2],
) {
    let p = state.turn as usize;
    let empty = state.empty_slots();
    let top_draw_bonus: i32 = match next_draw {
        Some(Card::Joker) => 60,
        Some(Card::Rank(r)) if (r as usize) < NUM_RANKS => match state.board[r as usize] {
            SlotState::Empty => match score_placement(&state.board, r as usize) {
                7 => 55,
                4 => 15,
                _ => 0,
            },
            SlotState::Joker if empty >= 5 => 30,
            _ => -20,
        },
        _ => 0,
    };
    moves.sort_by_key(|&mv| {
        let code = encode_canon_move(state, mv);
        if tt_code != 0 && code == tt_code {
            return std::cmp::Reverse(10_000);
        }
        let killer_bonus = if killers[0] != 0 && code == killers[0] {
            250
        } else if killers[1] != 0 && code == killers[1] {
            200
        } else {
            0
        };
        let prio: i32 = match mv {
            PortauMove::Place { hand_idx, slot } => {
                let s = slot as usize;
                let card = state.hands[p][hand_idx as usize];
                if matches!(card, Card::Rank(r) if r as usize == s)
                    && state.board[s] == SlotState::Joker
                {
                    if empty >= 5 { 75 } else { 25 }
                } else {
                    let pts = score_placement(&state.board, s) as i32;
                    if card == Card::Joker {
                        match pts {
                            7 => 105,
                            4 => 30,
                            _ => -5,
                        }
                    } else {
                        pts * 15 + 8
                    }
                }
            }
            PortauMove::SwapOne { hand_idx } => match state.hands[p][hand_idx as usize] {
                Card::Rank(r) if state.board[r as usize] == SlotState::Normal => 45 + top_draw_bonus,
                Card::Joker => -20,
                _ => 10 + top_draw_bonus,
            },
            PortauMove::SwapAll => -10,
        };
        std::cmp::Reverse(prio + killer_bonus)
    });
}

/// Leaf evaluation that folds upcoming known-deck draws directly into point advantage
/// before the smooth win-probability curve (staying strictly inside `(-99.5, +99.5)`
/// so proven terminal wins/losses `±100.5+` always dominate).
fn evaluate_leaf(state: &PortauState, deck_pos: usize, known_deck: &[Card]) -> f32 {
    let empty = state.empty_slots();
    if empty == 0 {
        return terminal_utility(state.scores);
    }
    if known_deck.is_empty() {
        return evaluate_state(state);
    }
    let mut adv = evaluate_state_adv(state, empty);

    // Track ranks already held by each player so duplicate draws are valued as dead (-0.55).
    let mut has_rank = [[false; NUM_RANKS]; 2];
    let mut active_playable = false;
    let cur_p = state.turn as usize;
    for p in 0..2 {
        for &c in &state.hands[p] {
            match c {
                Card::Joker => {
                    if p == cur_p {
                        active_playable = true;
                    }
                }
                Card::Rank(r) if (r as usize) < NUM_RANKS => {
                    let ru = r as usize;
                    has_rank[p][ru] = true;
                    if p == cur_p && state.board[ru] != SlotState::Normal {
                        active_playable = true;
                    }
                }
                _ => {}
            }
        }
    }

    let card_val = |c: Card, recipient: usize, seen: &mut [[bool; NUM_RANKS]; 2]| -> f32 {
        match c {
            Card::Joker => {
                if empty >= 3 {
                    4.8
                } else {
                    3.5
                }
            }
            Card::Rank(r) if (r as usize) < NUM_RANKS => {
                let ru = r as usize;
                if seen[recipient][ru] {
                    return -0.55;
                }
                seen[recipient][ru] = true;
                match state.board[ru] {
                    SlotState::Empty => match score_placement(&state.board, ru) {
                        7 => 2.4,
                        4 => 0.75,
                        _ => 0.25,
                    },
                    SlotState::Joker => {
                        if empty >= 3 {
                            1.8
                        } else {
                            0.0
                        }
                    }
                    SlotState::Normal => -0.65,
                }
            }
            _ => 0.0,
        }
    };

    if !active_playable {
        // Active player is forced to SwapAll and receives the next 4 cards (or swaps into them).
        let sign_cur = if cur_p == 0 { 1.0 } else { -1.0 };
        for i in 0..HAND_SIZE {
            if let Some(&c) = known_deck.get(deck_pos + i) {
                adv += sign_cur * card_val(c, cur_p, &mut has_rank) * 0.45;
            }
        }
    } else {
        const WEIGHTS: [f32; 4] = [0.60, 0.42, 0.22, 0.12];
        let look = empty.min(WEIGHTS.len());
        for (i, &w) in WEIGHTS.iter().take(look).enumerate() {
            if let Some(&c) = known_deck.get(deck_pos + i) {
                let recipient = (cur_p + i) & 1;
                let sign = if recipient == 0 { 1.0 } else { -1.0 };
                adv += sign * card_val(c, recipient, &mut has_rank) * w;
            }
        }
    }

    let scale = 3.2 + 1.15 * empty as f32;
    96.0 * (adv / scale).tanh() + 0.12 * adv.clamp(-25.0, 25.0)
}

#[allow(clippy::too_many_arguments)]
fn alphabeta(
    state: &PortauState,
    depth: u8,
    mut alpha: f32,
    mut beta: f32,
    swap_chain: u8,
    min_swap_idx: u8,
    ply: usize,
    chance_plies: u8,
    allow_swap_one: bool,
    deck_pos: usize,
    ctx: &mut SearchCtx<'_>,
) -> f32 {
    if ctx.aborted || ctx.tick_node() {
        ctx.hit_leaf = true;
        return evaluate_leaf(state, deck_pos, ctx.known_deck);
    }
    if state.is_terminal() {
        return terminal_utility(state.scores);
    }
    if depth == 0 {
        ctx.hit_leaf = true;
        return evaluate_leaf(state, deck_pos, ctx.known_deck);
    }

    let key = state.hash_key(swap_chain, min_swap_idx, deck_pos);
    let idx = (key as usize) & ctx.tt_mask;
    let entry = ctx.tt[idx];
    let mut tt_code = 0u8;
    if entry.bound != 0 && entry.key == key {
        tt_code = entry.best_move;
        if entry.depth >= depth {
            match entry.bound {
                1 => {
                    if entry.depth < u8::MAX {
                        ctx.hit_leaf = true;
                    }
                    return entry.value;
                }
                2 if entry.value >= beta => {
                    if entry.depth < u8::MAX {
                        ctx.hit_leaf = true;
                    }
                    return entry.value;
                }
                3 if entry.value <= alpha => {
                    if entry.depth < u8::MAX {
                        ctx.hit_leaf = true;
                    }
                    return entry.value;
                }
                _ => {}
            }
        }
    }

    let prev_hit_leaf = ctx.hit_leaf;
    ctx.hit_leaf = false;

    let orig_alpha = alpha;
    let orig_beta = beta;
    let maximizing = state.turn == 0;
    let known = !ctx.known_deck.is_empty();
    let empty = state.empty_slots();
    let p = state.turn as usize;
    let can_legally_swap = allow_swap_one && state.swaps_left[p] > 0 && state.scores[p] >= 1 && state.deck_total() > 0;
    let next_draw = if known {
        ctx.known_deck.get(deck_pos).copied()
    } else {
        None
    };

    let (include_swaps, opp_dead_only) = if known {
        if maximizing {
            // Player 0 knows deck order: allow up to 3-swap digs in late endgame, 2-swap at depth >= 3,
            // and skip speculative swaps at heuristic frontier depth == 1 unless top draw is high-value.
            let max_chain = if empty <= 3 {
                3
            } else if depth >= 3 {
                2
            } else {
                1
            };
            let top_strong = match next_draw {
                Some(Card::Joker) => true,
                Some(Card::Rank(r)) if (r as usize) < NUM_RANKS => {
                    state.board[r as usize] == SlotState::Joker
                        || (state.board[r as usize] == SlotState::Empty
                            && score_placement(&state.board, r as usize) == 7)
                }
                _ => false,
            };
            let inc = can_legally_swap
                && swap_chain < max_chain
                && (empty <= 3 || depth >= 2 || (swap_chain == 0 && top_strong));
            if can_legally_swap && !inc && swap_chain < 2 {
                ctx.hit_leaf = true;
            }
            (inc, false)
        } else {
            // Opponent does NOT read memory: allow at most 1 dead/duplicate-card swap when deep enough.
            let inc = can_legally_swap && swap_chain == 0 && (empty <= 3 || depth >= 3);
            if can_legally_swap && !inc && swap_chain == 0 {
                ctx.hit_leaf = true;
            }
            (inc, true)
        }
    } else {
        (can_legally_swap && swap_chain < 1 && depth >= 2, false)
    };

    let mut moves = state.legal_moves(include_swaps);
    if known {
        prune_known_swaps(state, &mut moves, min_swap_idx, opp_dead_only);
    }
    let killers = if ply < MAX_PLY { ctx.killers[ply] } else { [0, 0] };
    order_moves_with_hints(state, &mut moves, next_draw, tt_code, killers);

    let has_placement = moves
        .iter()
        .any(|m| matches!(m, PortauMove::Place { .. }));

    let mut best = if maximizing {
        f32::NEG_INFINITY
    } else {
        f32::INFINITY
    };
    let mut best_mv: Option<PortauMove> = None;

    for (m_idx, mv) in moves.into_iter().enumerate() {
        if has_placement && matches!(mv, PortauMove::SwapAll) && depth <= if known { 1 } else { 2 } {
            continue;
        }
        let val = if known && m_idx > 0 && depth >= 3 {
            // Principal Variation Search (zero-window probe first, re-search only if it improves bound).
            let probe = if maximizing {
                eval_move_in_tree(
                    state,
                    mv,
                    depth,
                    alpha,
                    alpha + 0.01,
                    swap_chain,
                    ply,
                    0,
                    allow_swap_one,
                    deck_pos,
                    ctx,
                )
            } else {
                eval_move_in_tree(
                    state,
                    mv,
                    depth,
                    beta - 0.01,
                    beta,
                    swap_chain,
                    ply,
                    0,
                    allow_swap_one,
                    deck_pos,
                    ctx,
                )
            };
            if !ctx.aborted && ((maximizing && probe > alpha && probe < beta) || (!maximizing && probe < beta && probe > alpha)) {
                eval_move_in_tree(
                    state,
                    mv,
                    depth,
                    alpha,
                    beta,
                    swap_chain,
                    ply,
                    0,
                    allow_swap_one,
                    deck_pos,
                    ctx,
                )
            } else {
                probe
            }
        } else {
            eval_move_in_tree(
                state,
                mv,
                depth,
                alpha,
                beta,
                swap_chain,
                ply,
                chance_plies,
                allow_swap_one,
                deck_pos,
                ctx,
            )
        };
        if ctx.aborted {
            ctx.hit_leaf = true;
            return if best.is_finite() {
                best
            } else {
                evaluate_leaf(state, deck_pos, ctx.known_deck)
            };
        }
        if maximizing {
            if val > best {
                best = val;
                best_mv = Some(mv);
            }
            if best > alpha {
                alpha = best;
            }
        } else {
            if val < best {
                best = val;
                best_mv = Some(mv);
            }
            if best < beta {
                beta = best;
            }
        }
        if alpha >= beta {
            let code = encode_canon_move(state, mv);
            if code != tt_code {
                ctx.record_killer(ply, code);
            }
            break;
        }
    }

    let exact_terminal = known && !ctx.hit_leaf && !ctx.aborted;
    ctx.hit_leaf |= prev_hit_leaf;

    if !ctx.aborted && best.is_finite() {
        let bound = if best <= orig_alpha {
            3
        } else if best >= orig_beta {
            2
        } else {
            1
        };
        let store_depth = if exact_terminal { u8::MAX } else { depth };
        let prev = ctx.tt[idx];
        if prev.bound == 0 || prev.key != key || store_depth >= prev.depth {
            ctx.tt[idx] = TtEntry {
                key,
                value: best,
                best_move: best_mv.map(|m| encode_canon_move(state, m)).unwrap_or(0),
                depth: store_depth,
                bound,
            };
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn eval_move_in_tree(
    state: &PortauState,
    mv: PortauMove,
    depth: u8,
    alpha: f32,
    beta: f32,
    swap_chain: u8,
    ply: usize,
    chance_plies: u8,
    allow_swap_one: bool,
    deck_pos: usize,
    ctx: &mut SearchCtx<'_>,
) -> f32 {
    match mv {
        PortauMove::Place { hand_idx, slot } => {
            // Joker steal is completely deterministic (no deck draw!).
            if state.is_joker_steal(mv) {
                let next = state.apply_place(hand_idx, slot, None);
                return alphabeta(
                    &next,
                    depth - 1,
                    alpha,
                    beta,
                    0,
                    0,
                    ply + 1,
                    chance_plies.saturating_sub(1),
                    allow_swap_one,
                    deck_pos,
                    ctx,
                );
            }

            // Known ordered deck: deterministic exact draw with zero chance branching!
            if !ctx.known_deck.is_empty() {
                let drawn = ctx.known_deck.get(deck_pos).copied();
                let next_pos = if drawn.is_some() { deck_pos + 1 } else { deck_pos };
                let child = state.apply_place(hand_idx, slot, drawn);
                if child.is_terminal() {
                    return terminal_utility(child.scores);
                }
                return alphabeta(
                    &child,
                    depth - 1,
                    alpha,
                    beta,
                    0,
                    0,
                    ply + 1,
                    0,
                    allow_swap_one,
                    next_pos,
                    ctx,
                );
            }

            // Placement onto an empty slot draws 1 card.
            let next_base = state.apply_place(hand_idx, slot, None);
            if next_base.is_terminal() {
                return terminal_utility(next_base.scores);
            }

            // If we have chance plies left (or tiny endgame), integrate exact/compact chance nodes!
            if chance_plies > 0 && state.deck_total() > 0 {
                let buckets = compressed_draw_buckets(&next_base);
                let total_w: f32 = buckets.iter().map(|&(_, w)| w as f32).sum();
                if total_w > 0.0 {
                    let mut exp = 0.0f32;
                    for (card, w) in buckets {
                        let child = state.apply_place(hand_idx, slot, Some(card));
                        let v = alphabeta(
                            &child,
                            depth - 1,
                            -200.0,
                            200.0,
                            0,
                            0,
                            ply + 1,
                            chance_plies - 1,
                            allow_swap_one,
                            deck_pos,
                            ctx,
                        );
                        exp += (w as f32 / total_w) * v;
                        if ctx.aborted {
                            return exp;
                        }
                    }
                    return exp;
                }
            }

            // Fast deep continuation: keep empty slot for unknown replacement card and add
            // analytic expected-draw value from the exact remaining deck.
            let actor = state.turn as usize;
            let bonus = expected_unknown_draw_bonus(&next_base, actor);
            let child_v = alphabeta(
                &next_base,
                depth - 1,
                alpha - bonus,
                beta - bonus,
                0,
                0,
                ply + 1,
                0,
                allow_swap_one,
                deck_pos,
                ctx,
            );
            child_v + bonus
        }
        PortauMove::SwapOne { hand_idx } => {
            if !ctx.known_deck.is_empty() {
                let Some(&card) = ctx.known_deck.get(deck_pos) else {
                    ctx.hit_leaf = true;
                    return evaluate_state(state);
                };
                let child = state.apply_swap_one(hand_idx, Some(card));
                return alphabeta(
                    &child,
                    depth,
                    alpha,
                    beta,
                    swap_chain + 1,
                    hand_idx + 1,
                    ply + 1,
                    0,
                    allow_swap_one,
                    deck_pos + 1,
                    ctx,
                );
            }
            // Exact expectation over all compressed draw buckets (same player moves next!).
            let buckets = compressed_draw_buckets(state);
            let total_w: f32 = buckets.iter().map(|&(_, w)| w as f32).sum();
            if total_w <= 0.0 {
                return evaluate_state(state);
            }
            let mut exp = 0.0f32;
            for (card, w) in buckets {
                let child = state.apply_swap_one(hand_idx, Some(card));
                let v = alphabeta(
                    &child,
                    depth - 1,
                    -200.0,
                    200.0,
                    swap_chain + 1,
                    0,
                    ply + 1,
                    0,
                    false,
                    deck_pos,
                    ctx,
                );
                exp += (w as f32 / total_w) * v;
                if ctx.aborted {
                    return exp;
                }
            }
            exp
        }
        PortauMove::SwapAll => {
            if !ctx.known_deck.is_empty() {
                let mut drawn = [Card::Empty; HAND_SIZE];
                let mut used = 0usize;
                for slot in &mut drawn {
                    if let Some(&c) = ctx.known_deck.get(deck_pos + used) {
                        *slot = c;
                        used += 1;
                    }
                }
                let child = state.apply_swap_all(drawn);
                return alphabeta(
                    &child,
                    depth.saturating_sub(1),
                    alpha,
                    beta,
                    0,
                    0,
                    ply + 1,
                    0,
                    allow_swap_one,
                    deck_pos + used,
                    ctx,
                );
            }
            // Fast 3-sample expectation inside tree (root uses full stratified sampling).
            eval_swap_all_sampled(
                state,
                depth.saturating_sub(1),
                3,
                ply + 1,
                allow_swap_one,
                deck_pos,
                ctx,
            )
        }
    }
}

/// Deterministic xorshift64 PRNG for repeatable Monte Carlo `SwapAll` evaluation.
#[inline]
fn xorshift64(seed: &mut u64) -> u64 {
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    x
}

fn sample_hand_from_deck(deck: &[u8; DECK_BUCKETS], rng: &mut u64) -> [Card; HAND_SIZE] {
    let mut pool = *deck;
    let mut total: u16 = pool.iter().map(|&c| c as u16).sum();
    let mut drawn = [Card::Empty; HAND_SIZE];
    for slot in &mut drawn {
        if total == 0 {
            break;
        }
        let mut pick = (xorshift64(rng) % total as u64) as u16;
        for b in 0..DECK_BUCKETS {
            let cnt = pool[b] as u16;
            if pick < cnt {
                pool[b] -= 1;
                total -= 1;
                *slot = Card::from_bucket(b);
                break;
            }
            pick -= cnt;
        }
    }
    drawn
}

fn eval_swap_all_sampled(
    state: &PortauState,
    depth: u8,
    samples: usize,
    ply: usize,
    allow_swap_one: bool,
    deck_pos: usize,
    ctx: &mut SearchCtx<'_>,
) -> f32 {
    if state.deck_total() == 0 {
        let mut pass = *state;
        pass.fresh_mask[state.turn as usize] = 0;
        pass.turn = 1 - state.turn;
        return alphabeta(&pass, depth, -200.0, 200.0, 0, 0, ply, 0, allow_swap_one, deck_pos, ctx);
    }
    let n = samples.max(1);
    let mut rng = state.hash_key(7, 0, deck_pos) ^ ((depth as u64) << 56) ^ 0x9e37_79b9_7f4a_7c15;
    if rng == 0 {
        rng = 0xdead_beef_cafe_babe;
    }
    let mut sum = 0.0f32;
    let mut done = 0usize;
    for _ in 0..n {
        let drawn = sample_hand_from_deck(&state.deck, &mut rng);
        let child = state.apply_swap_all(drawn);
        let v = alphabeta(&child, depth, -200.0, 200.0, 0, 0, ply, 0, allow_swap_one, deck_pos, ctx);
        sum += v;
        done += 1;
        if ctx.aborted {
            break;
        }
    }
    sum / (done.max(1) as f32)
}

/// Evaluates a single root move with **exact** expectation over the remaining unseen deck
/// (or exact deterministic continuation when `ctx.known_deck` is populated from memory).
fn eval_root_move(
    state: &PortauState,
    mv: PortauMove,
    depth: u8,
    cfg: SolverConfig,
    ctx: &mut SearchCtx<'_>,
) -> f32 {
    if !ctx.known_deck.is_empty() {
        return eval_move_in_tree(
            state,
            mv,
            depth,
            -200.0,
            200.0,
            0,
            0,
            0,
            cfg.allow_swap_one_in_search,
            0,
            ctx,
        );
    }

    let empty = state.empty_slots();
    // In deep endgame (<= 4 empty slots), enable exact chance node at ply 1 as well!
    let child_chance_plies = if empty <= 4 && depth >= 2 { 1 } else { 0 };

    match mv {
        PortauMove::Place { hand_idx, slot } => {
            if state.is_joker_steal(mv) {
                let next = state.apply_place(hand_idx, slot, None);
                return alphabeta(
                    &next,
                    depth.saturating_sub(1),
                    -200.0,
                    200.0,
                    0,
                    0,
                    1,
                    child_chance_plies,
                    cfg.allow_swap_one_in_search,
                    0,
                    ctx,
                );
            }
            let next_base = state.apply_place(hand_idx, slot, None);
            if next_base.is_terminal() {
                return terminal_utility(next_base.scores);
            }
            if state.deck_total() == 0 {
                return alphabeta(
                    &next_base,
                    depth.saturating_sub(1),
                    -200.0,
                    200.0,
                    0,
                    0,
                    1,
                    child_chance_plies,
                    cfg.allow_swap_one_in_search,
                    0,
                    ctx,
                );
            }
            let buckets = compressed_draw_buckets(&next_base);
            let total_w: f32 = buckets.iter().map(|&(_, w)| w as f32).sum();
            if total_w <= 0.0 {
                return evaluate_state(&next_base);
            }
            let mut exp = 0.0f32;
            for (card, w) in buckets {
                let child = state.apply_place(hand_idx, slot, Some(card));
                let v = alphabeta(
                    &child,
                    depth.saturating_sub(1),
                    -200.0,
                    200.0,
                    0,
                    0,
                    1,
                    child_chance_plies,
                    cfg.allow_swap_one_in_search,
                    0,
                    ctx,
                );
                exp += (w as f32 / total_w) * v;
                if ctx.aborted {
                    return exp;
                }
            }
            exp
        }
        PortauMove::SwapOne { hand_idx } => {
            let buckets = compressed_draw_buckets(state);
            let total_w: f32 = buckets.iter().map(|&(_, w)| w as f32).sum();
            if total_w <= 0.0 {
                return evaluate_state(state);
            }
            // SwapOne keeps our turn (0 placements), so match Place's exact total placement
            // horizon (`depth`) to eliminate odd-even leaf turn bias.
            let mut exp = 0.0f32;
            for (card, w) in buckets {
                let child = state.apply_swap_one(hand_idx, Some(card));
                let v = alphabeta(
                    &child,
                    depth,
                    -200.0,
                    200.0,
                    1,
                    0,
                    1,
                    0,
                    false,
                    0,
                    ctx,
                );
                exp += (w as f32 / total_w) * v;
                if ctx.aborted {
                    return exp;
                }
            }
            exp
        }
        PortauMove::SwapAll => eval_swap_all_sampled(
            state,
            depth.saturating_sub(1).min(3),
            cfg.swap_all_samples,
            1,
            cfg.allow_swap_one_in_search,
            0,
            ctx,
        ),
    }
}

/// Extracts a concrete multi-move Principal Variation over the visible hands (and known ordered deck when available).
fn extract_forecast(
    norm: &PortauState,
    first_mv: PortauMove,
    max_plies: usize,
    flipped: bool,
    known_deck: &[Card],
    tt: &[TtEntry],
    root_depth: u8,
) -> Vec<ForecastStep> {
    let mut out = Vec::with_capacity(max_plies);
    let mut cur = *norm;
    let mut mv = first_mv;
    let mut deck_pos = 0usize;
    let mut swap_chain = 0u8;
    let mut min_swap_idx;
    let mut rem_search_depth = root_depth;
    let known = !known_deck.is_empty();
    let tt_mask = tt.len().saturating_sub(1);

    for step in 0..max_plies {
        let p = cur.turn as usize;
        let card = match mv {
            PortauMove::Place { hand_idx, .. } | PortauMove::SwapOne { hand_idx } => {
                cur.hands[p][hand_idx as usize]
            }
            PortauMove::SwapAll => Card::Empty,
        };
        let immediate_pts = cur.immediate_points(mv);
        let is_joker_steal = cur.is_joker_steal(mv);

        let next = match mv {
            PortauMove::Place { hand_idx, slot } => {
                swap_chain = 0;
                min_swap_idx = 0;
                rem_search_depth = rem_search_depth.saturating_sub(1);
                if is_joker_steal {
                    cur.apply_place(hand_idx, slot, None)
                } else if known {
                    let drawn = known_deck.get(deck_pos).copied();
                    if drawn.is_some() {
                        deck_pos += 1;
                    }
                    cur.apply_place(hand_idx, slot, drawn)
                } else {
                    cur.apply_place(hand_idx, slot, None)
                }
            }
            PortauMove::SwapOne { hand_idx } => {
                swap_chain = swap_chain.saturating_add(1);
                min_swap_idx = hand_idx + 1;
                if known {
                    let drawn = known_deck.get(deck_pos).copied();
                    if drawn.is_some() {
                        deck_pos += 1;
                    }
                    cur.apply_swap_one(hand_idx, drawn)
                } else {
                    cur.apply_swap_one(hand_idx, None)
                }
            }
            PortauMove::SwapAll => {
                swap_chain = 0;
                min_swap_idx = 0;
                rem_search_depth = rem_search_depth.saturating_sub(1);
                let mut drawn = [Card::Empty; HAND_SIZE];
                if known {
                    for slot in &mut drawn {
                        if let Some(&c) = known_deck.get(deck_pos) {
                            *slot = c;
                            deck_pos += 1;
                        }
                    }
                }
                cur.apply_swap_all(drawn)
            }
        };

        let score_after = if flipped {
            [next.scores[1], next.scores[0]]
        } else {
            next.scores
        };
        let actor = if flipped { 1 - cur.turn } else { cur.turn };

        out.push(ForecastStep {
            actor,
            mv,
            card,
            immediate_pts,
            is_joker_steal,
            score_after,
        });

        // Stop forecast after unknown random-draw swaps or terminal board.
        if (!known && !matches!(mv, PortauMove::Place { .. }))
            || next.is_terminal()
            || step + 1 >= max_plies
        {
            break;
        }
        cur = next;

        let allow_swaps = known && swap_chain < if cur.turn == 0 { 3 } else { 1 };
        let mut moves = cur.legal_moves(allow_swaps);
        if known {
            prune_known_swaps(&cur, &mut moves, min_swap_idx, cur.turn == 1);
        }
        if moves.is_empty() {
            break;
        }

        // Prefer the exact Principal Variation move stored in the main search TT.
        if known && rem_search_depth >= 1 && !tt.is_empty() {
            let key = cur.hash_key(swap_chain, min_swap_idx, deck_pos);
            let entry = tt[(key as usize) & tt_mask];
            if entry.key == key && entry.depth >= rem_search_depth && entry.best_move != 0 {
                if let Some(&tm) = moves.iter().find(|&&m| encode_canon_move(&cur, m) == entry.best_move) {
                    mv = tm;
                    continue;
                }
            }
        }

        order_moves(&cur, &mut moves);

        let rem_depth = ((max_plies - step - 1) as u8).clamp(1, if known { 5 } else { 4 });
        let mut pv_ctx = SearchCtx::new(
            SolverConfig {
                time_budget_ms: 0,
                max_depth: rem_depth,
                max_nodes: 20_000,
                swap_all_samples: 3,
                allow_swap_one_in_search: allow_swaps,
            },
            known_deck,
        );
        let maximizing = cur.turn == 0;
        let mut best_mv = moves[0];
        let mut best_val = if maximizing {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        };
        for cand in moves {
            let v = eval_move_in_tree(
                &cur,
                cand,
                rem_depth,
                -200.0,
                200.0,
                swap_chain,
                0,
                0,
                allow_swaps,
                deck_pos,
                &mut pv_ctx,
            );
            if (maximizing && v > best_val) || (!maximizing && v < best_val) {
                best_val = v;
                best_mv = cand;
            }
        }
        mv = best_mv;
    }

    out
}

/// Computes the strongest move for the active player using iterative-deepening Expectiminimax.
///
/// Always evaluates from player `state.turn`'s perspective (returning `expected_value` as
/// player-to-move's advantage so both player 0 and player 1 can invoke `solve` identically).
pub fn solve(state: &PortauState, cfg: SolverConfig) -> SearchResult {
    solve_with_known_deck(state, cfg, &[])
}

/// Like [`solve`], but when `known_deck` is non-empty (exact remaining deck in draw order read
/// from memory), replaces chance branching with exact deterministic draws for deep Alpha-Beta.
pub fn solve_with_known_deck(
    state: &PortauState,
    cfg: SolverConfig,
    known_deck: &[Card],
) -> SearchResult {
    let start = Instant::now();
    if state.is_terminal() {
        return SearchResult {
            best_move: None,
            ranked_moves: Vec::new(),
            forecast: Vec::new(),
            depth_reached: 0,
            nodes_searched: 0,
            elapsed_ms: 0,
        };
    }

    // Normalize perspective so active player is always player 0 inside search.
    let flipped = state.turn == 1;
    let norm = if flipped {
        PortauState {
            board: state.board,
            hands: [state.hands[1], state.hands[0]],
            scores: [state.scores[1], state.scores[0]],
            swaps_left: [state.swaps_left[1], state.swaps_left[0]],
            fresh_mask: [state.fresh_mask[1], state.fresh_mask[0]],
            deck: state.deck,
            turn: 0,
        }
    } else {
        *state
    };

    let known = !known_deck.is_empty();
    let mut moves = norm.legal_moves(true);
    if known {
        prune_known_swaps(&norm, &mut moves, 0, false);
    } else {
        // Never waste a swap (-1 pt) discarding a Joker.
        moves.retain(|&m| !matches!(m, PortauMove::SwapOne { hand_idx } if norm.hands[0][hand_idx as usize] == Card::Joker));
    }
    order_moves_with_hints(&norm, &mut moves, known_deck.first().copied(), 0, [0, 0]);

    let mut effective_cfg = cfg;
    if known && effective_cfg.time_budget_ms > 0 {
        // Pure deterministic Alpha-Beta + PVS explores orders of magnitude faster than
        // Expectiminimax; raise node ceiling so iterative deepening uses its time budget
        // to solve deep into the endgame (or exact terminal).
        effective_cfg.max_nodes = effective_cfg.max_nodes.max(1_200_000);
    }
    let mut ctx = SearchCtx::new(effective_cfg, known_deck);
    let empty = norm.empty_slots();
    // Cap max depth sensibly to remaining plies (plus room for swaps/steals).
    let target_max_depth = if known {
        (empty as u8).saturating_add(6).min(18).max(effective_cfg.max_depth)
    } else {
        effective_cfg.max_depth.max(1).min((empty as u8).saturating_add(3))
    };

    let mut best_ranked: Vec<EvaluatedMove> = Vec::new();
    let mut depth_reached = 0u8;
    let mut prev_best_val = 0.0f32;

    for depth in 1..=target_max_depth {
        let mut iter_ranked = Vec::with_capacity(moves.len());
        let mut completed = true;
        let mut root_alpha = -200.0f32;
        ctx.hit_leaf = false;

        for (m_idx, &mv) in moves.iter().enumerate() {
            let val = if known && m_idx == 0 && depth >= 3 {
                // Aspiration window around previous depth's PV score, widening on fail-low/fail-high.
                let lo = (prev_best_val - 18.0).max(-200.0);
                let hi = (prev_best_val + 18.0).min(200.0);
                let v = eval_move_in_tree(
                    &norm,
                    mv,
                    depth,
                    lo,
                    hi,
                    0,
                    0,
                    0,
                    effective_cfg.allow_swap_one_in_search,
                    0,
                    &mut ctx,
                );
                if !ctx.aborted && (v <= lo || v >= hi) {
                    eval_move_in_tree(
                        &norm,
                        mv,
                        depth,
                        -200.0,
                        200.0,
                        0,
                        0,
                        0,
                        effective_cfg.allow_swap_one_in_search,
                        0,
                        &mut ctx,
                    )
                } else {
                    v
                }
            } else if known && m_idx > 0 && depth >= 2 {
                // Root PVS: zero-window probe against best move so far; re-search only if it improves.
                let probe = eval_move_in_tree(
                    &norm,
                    mv,
                    depth,
                    root_alpha,
                    root_alpha + 0.01,
                    0,
                    0,
                    0,
                    effective_cfg.allow_swap_one_in_search,
                    0,
                    &mut ctx,
                );
                if !ctx.aborted && probe > root_alpha {
                    eval_move_in_tree(
                        &norm,
                        mv,
                        depth,
                        root_alpha,
                        200.0,
                        0,
                        0,
                        0,
                        effective_cfg.allow_swap_one_in_search,
                        0,
                        &mut ctx,
                    )
                } else {
                    probe
                }
            } else {
                eval_root_move(&norm, mv, depth, effective_cfg, &mut ctx)
            };
            if ctx.aborted && depth > 1 {
                completed = false;
                break;
            }
            if val > root_alpha {
                root_alpha = val;
            }
            iter_ranked.push(EvaluatedMove {
                mv,
                immediate_pts: norm.immediate_points(mv),
                expected_value: val,
                win_prob: utility_to_win_prob(val),
                is_joker_steal: norm.is_joker_steal(mv),
            });
        }

        if completed || best_ranked.is_empty() {
            iter_ranked.sort_by(|a, b| b.expected_value.total_cmp(&a.expected_value));
            moves = iter_ranked.iter().map(|e| e.mv).collect();
            prev_best_val = iter_ranked.first().map(|e| e.expected_value).unwrap_or(0.0);
            best_ranked = iter_ranked;
            depth_reached = depth;
            if known && (!ctx.hit_leaf || prev_best_val >= 105.0) {
                break;
            }
        } else if known && iter_ranked.len() >= 2 {
            // Preserve a deeper refutation if an incomplete pass already found a move strictly
            // better than the previous PV move evaluated at the same depth.
            let prev_pv_val = iter_ranked[0].expected_value;
            if let Some(better) = iter_ranked
                .iter()
                .skip(1)
                .max_by(|a, b| a.expected_value.total_cmp(&b.expected_value))
            {
                if better.expected_value > prev_pv_val {
                    iter_ranked.sort_by(|a, b| b.expected_value.total_cmp(&a.expected_value));
                    best_ranked = iter_ranked;
                    depth_reached = depth;
                }
            }
        }
        if ctx.aborted {
            break;
        }
    }

    let best_move = best_ranked.first().copied();
    let forecast = best_move
        .map(|b| {
            let cap = if known { 6 } else { 5 };
            let extra = if known {
                3
            } else {
                usize::from(matches!(b.mv, PortauMove::SwapOne { .. }))
            };
            let max_plies = (empty + extra).clamp(1, cap);
            extract_forecast(
                &norm,
                b.mv,
                max_plies,
                flipped,
                known_deck,
                &ctx.tt,
                depth_reached,
            )
        })
        .unwrap_or_default();

    SearchResult {
        best_move,
        ranked_moves: best_ranked,
        forecast,
        depth_reached,
        nodes_searched: ctx.nodes,
        elapsed_ms: start.elapsed().as_millis() as u64,
    }
}

/// Tracks unseen deck counts incrementally across consecutive vision snapshots of the same match.
#[derive(Clone, Debug, Default)]
pub struct PortauDeckTracker {
    prev_board: Option<[SlotState; BOARD_SLOTS]>,
    prev_hands: Option<[[Card; HAND_SIZE]; 2]>,
    deck: [u8; DECK_BUCKETS],
    swaps_left: [u8; 2],
    fresh_mask: [u8; 2],
}

impl PortauDeckTracker {
    pub fn reset(&mut self) {
        self.prev_board = None;
        self.prev_hands = None;
        self.deck = [COPIES_PER_BUCKET; DECK_BUCKETS];
        self.swaps_left = [MAX_SWAPS_PER_MATCH, MAX_SWAPS_PER_MATCH];
        self.fresh_mask = [0, 0];
    }

    /// Reconciles a newly observed board/hands/scores/turn into a full `PortauState` with
    /// exact card counting across turns (auto-resets when a brand-new match starts).
    pub fn observe(
        &mut self,
        board: [SlotState; BOARD_SLOTS],
        hands: [[Card; HAND_SIZE]; 2],
        scores: [i16; 2],
        turn: u8,
    ) -> PortauState {
        let occupied = board.iter().filter(|&&s| s != SlotState::Empty).count();
        let prev_occupied = self
            .prev_board
            .map(|b| b.iter().filter(|&&s| s != SlotState::Empty).count())
            .unwrap_or(0);

        let is_new_match = self.prev_board.is_none() || occupied < prev_occupied;
        if is_new_match {
            self.deck = infer_remaining_deck(&board, &hands);
            self.swaps_left = [MAX_SWAPS_PER_MATCH, MAX_SWAPS_PER_MATCH];
            self.fresh_mask = [0, 0];
        } else if let Some(prev_hands) = self.prev_hands {
            // Decrement deck for any card that newly appeared in either hand (excluding stolen Jokers).
            let prev_jokers_on_board = self
                .prev_board
                .map(|b| b.iter().filter(|&&s| s == SlotState::Joker).count())
                .unwrap_or(0);
            let cur_jokers_on_board = board.iter().filter(|&&s| s == SlotState::Joker).count();
            let joker_stolen = cur_jokers_on_board < prev_jokers_on_board;

            for p in 0..2 {
                let mut prev_counts = [0u8; DECK_BUCKETS];
                let mut cur_counts = [0u8; DECK_BUCKETS];
                for &c in &prev_hands[p] {
                    if let Some(b) = c.bucket() {
                        prev_counts[b] += 1;
                    }
                }
                for &c in &hands[p] {
                    if let Some(b) = c.bucket() {
                        cur_counts[b] += 1;
                    }
                }
                for b in 0..DECK_BUCKETS {
                    let mut added = cur_counts[b].saturating_sub(prev_counts[b]);
                    if b == JOKER_BUCKET && joker_stolen && added > 0 {
                        added -= 1;
                    }
                    self.deck[b] = self.deck[b].saturating_sub(added);
                }
            }
            if occupied > prev_occupied {
                self.fresh_mask = [0, 0];
            }
        }

        self.prev_board = Some(board);
        self.prev_hands = Some(hands);

        PortauState {
            board,
            hands,
            scores,
            swaps_left: self.swaps_left,
            fresh_mask: self.fresh_mask,
            deck: self.deck,
            turn: turn.min(1),
        }
    }

    pub fn record_single_swap(&mut self, player: usize, hand_idx: u8) {
        if player < 2 {
            self.swaps_left[player] = self.swaps_left[player].saturating_sub(1);
            self.fresh_mask[player] |= 1 << (hand_idx.min(3));
        }
    }

    pub fn set_swaps_left(&mut self, player: usize, left: u8) {
        if player < 2 {
            self.swaps_left[player] = left.min(MAX_SWAPS_PER_MATCH);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_random_card(deck: &mut [u8; DECK_BUCKETS], rng: &mut u64) -> Card {
        let total: u16 = deck.iter().map(|&c| c as u16).sum();
        if total == 0 {
            return Card::Empty;
        }
        let mut pick = (xorshift64(rng) % total as u64) as u16;
        for b in 0..DECK_BUCKETS {
            let cnt = deck[b] as u16;
            if pick < cnt {
                deck[b] -= 1;
                return Card::from_bucket(b);
            }
            pick -= cnt;
        }
        Card::Empty
    }

    fn deal_random_game(rng: &mut u64, starting_player: u8) -> PortauState {
        let mut st = PortauState::default();
        st.turn = starting_player;
        // Seed 1 random normal card onto the board (matches real Portau start!).
        let seed_rank = (xorshift64(rng) % NUM_RANKS as u64) as usize;
        st.board[seed_rank] = SlotState::Normal;
        st.deck[seed_rank] -= 1;
        for p in 0..2 {
            for h in 0..HAND_SIZE {
                st.hands[p][h] = draw_random_card(&mut st.deck, rng);
            }
        }
        st
    }

    /// Baseline 1: Greedy immediate-points bot (typical human/NPC heuristic: picks highest
    /// immediate points, saves Joker on ties, steals Joker when no 7-pt play, swaps all if stuck).
    fn greedy_bot_move(state: &PortauState) -> PortauMove {
        let p = state.turn as usize;
        let moves = state.legal_moves(false);
        let mut best = PortauMove::SwapAll;
        let mut best_score = i32::MIN;
        for mv in moves {
            let s = match mv {
                PortauMove::Place { hand_idx, slot } => {
                    let pts = state.immediate_points(mv) as i32;
                    let is_steal = state.is_joker_steal(mv);
                    let is_joker = state.hands[p][hand_idx as usize] == Card::Joker;
                    if is_steal {
                        52
                    } else {
                        pts * 10 + if is_joker { 0 } else { 3 } + (slot as i32 == 6) as i32
                    }
                }
                PortauMove::SwapAll => -100,
                PortauMove::SwapOne { .. } => -50,
            };
            if s > best_score {
                best_score = s;
                best = mv;
            }
        }
        best
    }

    /// Baseline 2: Stronger 1-ply tactical bot (greedy + avoids gifting opponent an immediate 7-pt!).
    fn tactical_1ply_bot_move(state: &PortauState) -> PortauMove {
        let p = state.turn as usize;
        let opp = 1 - p;
        let moves = state.legal_moves(false);
        let mut best = PortauMove::SwapAll;
        let mut best_val = f32::NEG_INFINITY;
        for mv in moves {
            let v = match mv {
                PortauMove::Place { hand_idx, slot } => {
                    let mut next = state.apply_place(hand_idx, slot, None);
                    next.turn = opp as u8;
                    let my_pts = state.immediate_points(mv) as f32;
                    let opp_best = next
                        .legal_moves(false)
                        .into_iter()
                        .map(|m| next.immediate_points(m) as f32)
                        .fold(0.0f32, f32::max);
                    let joker_bonus = if state.is_joker_steal(mv) {
                        3.5
                    } else if state.hands[p][hand_idx as usize] == Card::Joker {
                        -2.2
                    } else {
                        0.0
                    };
                    my_pts - 0.85 * opp_best + joker_bonus
                }
                PortauMove::SwapAll => -5.0,
                PortauMove::SwapOne { .. } => -3.0,
            };
            if v > best_val {
                best_val = v;
                best = mv;
            }
        }
        best
    }

    fn play_match<F0, F1>(rng: &mut u64, starting_player: u8, mut bot0: F0, mut bot1: F1) -> i16
    where
        F0: FnMut(&PortauState) -> PortauMove,
        F1: FnMut(&PortauState) -> PortauMove,
    {
        let mut st = deal_random_game(rng, starting_player);
        let mut safety_plies = 0u32;
        while !st.is_terminal() && safety_plies < 120 {
            safety_plies += 1;
            let mv = if st.turn == 0 { bot0(&st) } else { bot1(&st) };
            match mv {
                PortauMove::Place { hand_idx, slot } => {
                    if st.is_joker_steal(mv) {
                        st = st.apply_place(hand_idx, slot, None);
                    } else {
                        let drawn = draw_random_card(&mut st.deck, rng);
                        st = st.apply_place(hand_idx, slot, Some(drawn));
                    }
                }
                PortauMove::SwapOne { hand_idx } => {
                    let drawn = draw_random_card(&mut st.deck, rng);
                    st = st.apply_swap_one(hand_idx, Some(drawn));
                }
                PortauMove::SwapAll => {
                    let drawn = [
                        draw_random_card(&mut st.deck, rng),
                        draw_random_card(&mut st.deck, rng),
                        draw_random_card(&mut st.deck, rng),
                        draw_random_card(&mut st.deck, rng),
                    ];
                    st = st.apply_swap_all(drawn);
                }
            }
            // Safety fallback if deck emptied after excessive swaps: replenish unseen pool.
            if st.deck_total() == 0 && !st.is_terminal() {
                st.deck = infer_remaining_deck(&st.board, &st.hands);
            }
        }
        st.scores[0] - st.scores[1]
    }

    #[test]
    fn scoring_2_4_7_matches_official_rules() {
        let mut board = [SlotState::Empty; BOARD_SLOTS];
        board[5] = SlotState::Normal; // 6
        board[9] = SlotState::Normal; // 10

        // Outside both cards -> 2 pts
        assert_eq!(score_placement(&board, 0), 2);
        assert_eq!(score_placement(&board, 4), 2);
        assert_eq!(score_placement(&board, 12), 2);

        // Between 6 (idx 5) and 10 (idx 9):
        // idx 7 (card 8): dist left = 2, dist right = 2 -> 7 pts!
        assert_eq!(score_placement(&board, 7), 7);
        // idx 6 (card 7): dist left = 1, dist right = 3 -> 4 pts!
        assert_eq!(score_placement(&board, 6), 4);
        // idx 8 (card 9): dist left = 3, dist right = 1 -> 4 pts!
        assert_eq!(score_placement(&board, 8), 4);

        // Nearest neighbors only: adding card at idx 4 does NOT change idx 7's neighbors (5 & 9).
        board[4] = SlotState::Normal;
        assert_eq!(score_placement(&board, 7), 7);
    }

    #[test]
    fn joker_steal_gives_zero_points_replaces_card_and_switches_turn() {
        let mut st = PortauState::default();
        st.board[5] = SlotState::Normal;
        st.board[6] = SlotState::Joker;
        st.board[7] = SlotState::Normal;
        st.hands[0] = [Card::Rank(6), Card::Rank(0), Card::Rank(1), Card::Rank(2)];
        st.deck = infer_remaining_deck(&st.board, &st.hands);
        let deck_before = st.deck_total();

        let mv = PortauMove::Place {
            hand_idx: 0,
            slot: 6,
        };
        assert!(st.is_joker_steal(mv));
        assert_eq!(st.immediate_points(mv), 0);

        let next = st.apply_place(0, 6, None);
        assert_eq!(next.scores[0], 0);
        assert_eq!(next.board[6], SlotState::Normal);
        assert_eq!(next.hands[0][0], Card::Joker);
        assert_eq!(next.deck_total(), deck_before);
        assert_eq!(next.turn, 1);
    }

    #[test]
    fn swap_one_requires_score_and_blocks_fresh_reswap() {
        let mut st = PortauState::default();
        st.board[0] = SlotState::Normal;
        st.hands[0] = [Card::Rank(0), Card::Rank(1), Card::Rank(2), Card::Rank(3)];
        st.scores = [0, 0];
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        // Score == 0 -> SwapOne forbidden.
        assert!(!st
            .legal_moves(true)
            .iter()
            .any(|m| matches!(m, PortauMove::SwapOne { .. })));

        // Score == 1 -> SwapOne allowed, keeps turn, sets fresh_mask.
        st.scores[0] = 1;
        assert!(st
            .legal_moves(true)
            .contains(&PortauMove::SwapOne { hand_idx: 0 }));

        let after = st.apply_swap_one(0, Some(Card::Rank(8)));
        assert_eq!(after.turn, 0);
        assert_eq!(after.scores[0], 0);
        assert_eq!(after.swaps_left[0], 3);
        assert_eq!(after.fresh_mask[0], 1);
        assert_eq!(after.hands[0][0], Card::Rank(8));

        // Even with score restored, freshly drawn slot 0 cannot be swapped again this turn.
        let mut after_with_pts = after;
        after_with_pts.scores[0] = 5;
        assert!(!after_with_pts
            .legal_moves(true)
            .contains(&PortauMove::SwapOne { hand_idx: 0 }));
        assert!(after_with_pts
            .legal_moves(true)
            .contains(&PortauMove::SwapOne { hand_idx: 1 }));

        // SwapAll is forbidden when at least one legal placement exists (e.g. turn 1).
        assert!(!st.legal_moves(true).contains(&PortauMove::SwapAll));

        // SwapAll becomes legal when all 4 cards in hand are blocked by already-occupied slots.
        let mut stuck = PortauState::default();
        stuck.board[0] = SlotState::Normal;
        stuck.hands[0] = [Card::Rank(0), Card::Rank(0), Card::Rank(0), Card::Rank(0)];
        stuck.deck = infer_remaining_deck(&stuck.board, &stuck.hands);
        assert!(stuck.legal_moves(true).contains(&PortauMove::SwapAll));
    }

    #[test]
    fn solver_avoids_gifting_opponent_seven_point_center() {
        // Board has slot 2 (3) occupied. We hold slot 6 (7) and slot 10 (J).
        // Opponent visibly holds slot 4 (5) — the EXACT midpoint between 2 and 6!
        // Playing slot 6 (2 pts) gifts opponent slot 4 for +7 pts!
        // Playing slot 10 (2 pts) gives opponent NO 7-pt center (midpoint of 2..10 is 6, which we hold!).
        let mut st = PortauState::default();
        st.board[2] = SlotState::Normal;
        st.hands[0] = [Card::Rank(6), Card::Rank(10), Card::Rank(0), Card::Rank(1)];
        st.hands[1] = [Card::Rank(4), Card::Rank(8), Card::Rank(11), Card::Rank(12)];
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        let res = solve(
            &st,
            SolverConfig {
                time_budget_ms: 0,
                max_depth: 4,
                max_nodes: 40_000,
                swap_all_samples: 8,
                allow_swap_one_in_search: false,
            },
        );
        let best = res.best_move.expect("solver must find a move");
        assert_ne!(
            best.mv,
            PortauMove::Place {
                hand_idx: 0,
                slot: 6
            },
            "solver must NOT gift opponent the 7-point midpoint at slot 4; got {best:?}"
        );
    }

    #[test]
    fn solver_takes_exact_winning_play_in_endgame() {
        // 1 empty slot left (slot 7 = card 8 between 6 and 10 -> +7).
        // We are down by 5 (20 vs 25) and hold a Joker. Placing Joker at slot 7 wins 27-25!
        let mut st = PortauState::default();
        for s in 0..BOARD_SLOTS {
            if s != 7 {
                st.board[s] = SlotState::Normal;
            }
        }
        st.hands[0] = [Card::Joker, Card::Rank(0), Card::Rank(1), Card::Rank(2)];
        st.hands[1] = [Card::Rank(3), Card::Rank(4), Card::Rank(5), Card::Rank(6)];
        st.scores = [20, 25];
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        let res = solve(&st, SolverConfig::default());
        let best = res.best_move.expect("best move");
        assert_eq!(
            best.mv,
            PortauMove::Place {
                hand_idx: 0,
                slot: 7
            }
        );
        assert_eq!(best.immediate_pts, 7);
        assert!(best.expected_value > 100.0);
        assert_eq!(res.forecast.len(), 1);
        assert_eq!(res.forecast[0].mv, best.mv);
    }

    #[test]
    fn solver_preserves_joker_for_seven_and_prefers_seven_over_swap_one() {
        // Board has slots 3 (4) and 9 (10) occupied -> slot 6 (7) is +7, slots 4/5/7/8 are +4.
        // We hold 7 (natural +7), Q (playable +2), K (playable +2), and Joker.
        // Solver must take natural 7 -> 7 (+7) instead of swapping Q (-1) or spending Joker!
        let mut st = PortauState::default();
        st.board[3] = SlotState::Normal;
        st.board[9] = SlotState::Normal;
        st.hands[0] = [Card::Rank(6), Card::Rank(11), Card::Rank(12), Card::Joker];
        st.hands[1] = [Card::Rank(0), Card::Rank(1), Card::Rank(2), Card::Rank(10)];
        st.scores = [4, 4];
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        let res = solve(
            &st,
            SolverConfig {
                time_budget_ms: 0,
                max_depth: 5,
                max_nodes: 80_000,
                swap_all_samples: 8,
                allow_swap_one_in_search: true,
            },
        );
        let best = res.best_move.expect("best move");
        assert_eq!(
            best.mv,
            PortauMove::Place {
                hand_idx: 0,
                slot: 6
            },
            "expected natural 7->7 (+7), got {best:?}"
        );
        assert!(
            res.forecast.len() >= 3,
            "expected multi-move forecast, got {:?}",
            res.forecast
        );

        // Now remove natural 7 and keep only a +2 natural card + Joker, with NO +7 slot available
        // (slots 2 and 7 occupied -> slots 3..6 are +4, no equidistant midpoint).
        // With no swaps left, solver must preserve Joker by playing natural K (+2) instead of burning Joker on +4/+2!
        let mut save_st = PortauState::default();
        save_st.board[2] = SlotState::Normal;
        save_st.board[7] = SlotState::Normal;
        save_st.hands[0] = [Card::Joker, Card::Rank(12), Card::Rank(2), Card::Rank(7)];
        save_st.hands[1] = [Card::Rank(0), Card::Rank(1), Card::Rank(9), Card::Rank(10)];
        save_st.scores = [4, 4];
        save_st.swaps_left = [0, 0];
        save_st.deck = infer_remaining_deck(&save_st.board, &save_st.hands);

        let save_res = solve(
            &save_st,
            SolverConfig {
                time_budget_ms: 0,
                max_depth: 4,
                max_nodes: 50_000,
                swap_all_samples: 8,
                allow_swap_one_in_search: false,
            },
        );
        let save_best = save_res.best_move.expect("best move");
        assert_eq!(
            save_best.mv,
            PortauMove::Place {
                hand_idx: 1,
                slot: 12
            },
            "expected preserving Joker by playing natural K (+2) instead of burning Joker on +4/+2, got {save_best:?}"
        );

        // Extreme case: only Joker is playable (3 dead cards, no swaps, no +7 slot) -> use Joker on +4, not +2.
        let mut forced_st = save_st;
        forced_st.hands[0] = [Card::Joker, Card::Rank(2), Card::Rank(7), Card::Rank(2)];
        forced_st.deck = infer_remaining_deck(&forced_st.board, &forced_st.hands);
        let forced_res = solve(
            &forced_st,
            SolverConfig {
                time_budget_ms: 0,
                max_depth: 4,
                max_nodes: 50_000,
                swap_all_samples: 8,
                allow_swap_one_in_search: false,
            },
        );
        let forced_best = forced_res.best_move.expect("best move");
        assert_eq!(
            forced_best.immediate_pts, 4,
            "when forced to spend Joker with no +7 slot, must take +4 (not +2), got {forced_best:?}"
        );
    }

    #[test]
    fn known_deck_search_swaps_into_top_joker_and_blocks_reswap_via_fresh_mask() {
        // 1 empty slot left (slot 6 = card 7, between 5 and 7 -> +7).
        // We are down 18 vs 22; our hand is all dead cards except we have 1 swap left and
        // the next card on top of `known_deck` is a Joker -> SwapOne (-1) + Joker->7 (+7) = 24 vs 22 WIN!
        let mut st = PortauState::default();
        for s in 0..BOARD_SLOTS {
            if s != 6 {
                st.board[s] = SlotState::Normal;
            }
        }
        st.hands[0] = [Card::Rank(0), Card::Rank(1), Card::Rank(2), Card::Rank(3)];
        st.hands[1] = [Card::Rank(6), Card::Rank(5), Card::Rank(7), Card::Rank(8)];
        st.scores = [18, 22];
        st.swaps_left = [1, 0];
        st.fresh_mask = [1 << 0, 0]; // slot 0 already swapped this turn -> CANNOT swap slot 0!
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        let known_deck = [Card::Joker, Card::Rank(0), Card::Rank(1)];
        let res = solve_with_known_deck(&st, SolverConfig::default(), &known_deck);
        let best = res.best_move.expect("best move");
        assert!(
            matches!(best.mv, PortauMove::SwapOne { hand_idx } if hand_idx != 0),
            "must SwapOne a non-fresh card (not hand_idx 0) to draw top Joker; got {best:?}"
        );
        assert!(best.expected_value > 100.0, "must see exact win 24-22: {best:?}");
        assert!(
            res.forecast.len() >= 2 && res.forecast[1].immediate_pts == 7,
            "forecast must continue through known-deck swap to +7 win: {:?}",
            res.forecast
        );
    }

    #[test]
    fn known_deck_double_swap_digs_two_cards_deep_to_win() {
        // 1 empty slot left (slot 6 = 7, +7 pts). Score 18 vs 22, 2 swaps left, all 4 hand cards dead.
        // Deck top is [dead A, Joker]. Only a 2-swap chain on two distinct slots (-1, -1, +7 = 23 vs 22) wins!
        let mut st = PortauState::default();
        for s in 0..BOARD_SLOTS {
            if s != 6 {
                st.board[s] = SlotState::Normal;
            }
        }
        st.hands[0] = [Card::Rank(0), Card::Rank(1), Card::Rank(2), Card::Rank(3)];
        st.hands[1] = [Card::Rank(6), Card::Rank(5), Card::Rank(7), Card::Rank(8)];
        st.scores = [18, 22];
        st.swaps_left = [2, 0];
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        let known_deck = [Card::Rank(0), Card::Joker, Card::Rank(1)];
        let res = solve_with_known_deck(&st, SolverConfig::default(), &known_deck);
        let best = res.best_move.expect("best move");
        assert!(
            matches!(best.mv, PortauMove::SwapOne { .. }),
            "must start 2-swap dig for 2nd-card Joker, got {best:?}"
        );
        assert!(best.expected_value > 100.0, "must prove exact 23-22 win: {best:?}");
        assert!(
            res.forecast.len() >= 3,
            "forecast must show full SwapOne -> SwapOne -> Place(+7) chain: {:?}",
            res.forecast
        );
        match (res.forecast[0].mv, res.forecast[1].mv, res.forecast[2].mv) {
            (
                PortauMove::SwapOne { hand_idx: h0 },
                PortauMove::SwapOne { hand_idx: h1 },
                PortauMove::Place { slot: 6, .. },
            ) => {
                assert_ne!(h0, h1, "2nd swap must target a different slot (fresh_mask rule)");
                assert_eq!(res.forecast[2].immediate_pts, 7);
            }
            other => panic!("unexpected forecast chain: {other:?}"),
        }
    }

    #[test]
    fn benchmark_known_deck_dominates_expectiminimax() {
        let mut rng = 0x7a0c_0de5_2026_1337u64;
        let games = if cfg!(debug_assertions) { 30 } else { 80 };
        let kd_cfg = SolverConfig {
            time_budget_ms: 0,
            max_depth: 10,
            max_nodes: if cfg!(debug_assertions) { 8_000 } else { 40_000 },
            swap_all_samples: 6,
            allow_swap_one_in_search: true,
        };
        let em_cfg = SolverConfig {
            time_budget_ms: 0,
            max_depth: 4,
            max_nodes: if cfg!(debug_assertions) { 2_000 } else { 8_000 },
            swap_all_samples: 6,
            allow_swap_one_in_search: true,
        };

        let mut wins = 0u32;
        let mut losses = 0u32;
        let mut draws = 0u32;
        let mut diff_sum = 0i64;

        for i in 0..games {
            // Build and Fisher-Yates shuffle a full 56-card deck.
            let mut deck = Vec::with_capacity(56);
            for r in 0..BOARD_SLOTS {
                for _ in 0..4 {
                    deck.push(Card::Rank(r as u8));
                }
            }
            for _ in 0..4 {
                deck.push(Card::Joker);
            }
            for idx in (1..deck.len()).rev() {
                let j = (xorshift64(&mut rng) as usize) % (idx + 1);
                deck.swap(idx, j);
            }

            let mut st = PortauState::default();
            st.turn = (i % 2) as u8;
            let mut deck_pos = 0usize;
            for p in 0..2 {
                for h in 0..HAND_SIZE {
                    st.hands[p][h] = deck[deck_pos];
                    deck_pos += 1;
                }
            }
            st.deck = infer_remaining_deck(&st.board, &st.hands);

            let mut plies = 0u32;
            while !st.is_terminal() && plies < 120 {
                plies += 1;
                let mv = if st.turn == 0 {
                    solve_with_known_deck(&st, kd_cfg, &deck[deck_pos..])
                        .best_move
                        .unwrap()
                        .mv
                } else {
                    solve(&st, em_cfg).best_move.unwrap().mv
                };
                match mv {
                    PortauMove::Place { hand_idx, slot } => {
                        if st.is_joker_steal(mv) {
                            st = st.apply_place(hand_idx, slot, None);
                        } else {
                            let drawn = deck.get(deck_pos).copied();
                            if drawn.is_some() {
                                deck_pos += 1;
                            }
                            st = st.apply_place(hand_idx, slot, drawn);
                        }
                    }
                    PortauMove::SwapOne { hand_idx } => {
                        let drawn = deck.get(deck_pos).copied();
                        if drawn.is_some() {
                            deck_pos += 1;
                        }
                        st = st.apply_swap_one(hand_idx, drawn);
                    }
                    PortauMove::SwapAll => {
                        let mut drawn = [Card::Empty; HAND_SIZE];
                        for slot in &mut drawn {
                            if let Some(&c) = deck.get(deck_pos) {
                                *slot = c;
                                deck_pos += 1;
                            }
                        }
                        st = st.apply_swap_all(drawn);
                    }
                }
            }

            let diff = st.scores[0] - st.scores[1];
            diff_sum += diff as i64;
            if diff > 0 {
                wins += 1;
            } else if diff < 0 {
                losses += 1;
            } else {
                draws += 1;
            }
        }

        let win_rate = wins as f64 / (wins + losses).max(1) as f64;
        eprintln!(
            "[portau bench known-deck vs expectiminimax] {games} games: W={wins} L={losses} D={draws} \
             winrate={:.1}% avg_diff={:+.2}",
            win_rate * 100.0,
            diff_sum as f64 / games as f64
        );
        let min_win_rate = if cfg!(debug_assertions) { 0.78 } else { 0.90 };
        assert!(
            win_rate >= min_win_rate,
            "expected known-deck solver >= {:.0}% winrate vs Expectiminimax, got {:.1}% (W={wins} L={losses} D={draws})",
            min_win_rate * 100.0,
            win_rate * 100.0
        );
    }

    #[test]
    fn known_deck_triple_swap_dig_and_duplicate_rank_dominance() {
        // 1) Duplicate live rank in hand (two copies of rank 1 on empty slot 1) must be preferred
        // over discarding a unique live rank (rank 5) when pruning known-deck swaps.
        let mut dup_st = PortauState::default();
        dup_st.board[0] = SlotState::Normal;
        dup_st.hands[0] = [Card::Rank(5), Card::Rank(1), Card::Rank(1), Card::Rank(9)];
        dup_st.scores = [4, 4];
        dup_st.deck = infer_remaining_deck(&dup_st.board, &dup_st.hands);
        let mut moves = dup_st.legal_moves(true);
        prune_known_swaps(&dup_st, &mut moves, 0, false);
        let swap_indices: Vec<u8> = moves
            .iter()
            .filter_map(|&m| match m {
                PortauMove::SwapOne { hand_idx } => Some(hand_idx),
                _ => None,
            })
            .collect();
        assert_eq!(
            swap_indices,
            vec![1],
            "must keep only one duplicate-rank SwapOne (hand_idx 1), got {swap_indices:?}"
        );

        // 2) 1 empty slot left (slot 6 = +7). Down 19 vs 22, 3 swaps left, all 4 hand cards dead.
        // Deck top is [dead A, dead 2, Joker]. Only a 3-swap chain (-3, +7 = 23 vs 22) wins!
        let mut st = PortauState::default();
        for s in 0..BOARD_SLOTS {
            if s != 6 {
                st.board[s] = SlotState::Normal;
            }
        }
        st.hands[0] = [Card::Rank(0), Card::Rank(1), Card::Rank(2), Card::Rank(3)];
        st.hands[1] = [Card::Rank(6), Card::Rank(5), Card::Rank(7), Card::Rank(8)];
        st.scores = [19, 22];
        st.swaps_left = [3, 0];
        st.deck = infer_remaining_deck(&st.board, &st.hands);

        let known_deck = [Card::Rank(0), Card::Rank(1), Card::Joker, Card::Rank(2)];
        let res = solve_with_known_deck(&st, SolverConfig::default(), &known_deck);
        let best = res.best_move.expect("best move");
        assert!(
            matches!(best.mv, PortauMove::SwapOne { .. }),
            "must start 3-swap dig for 3rd-card Joker, got {best:?}"
        );
        assert!(
            best.expected_value > 100.0,
            "must prove exact 23-22 win via 3-swap chain: {best:?}"
        );
        assert!(
            res.forecast.len() >= 4 && res.forecast[3].immediate_pts == 7,
            "forecast must show SwapOne x3 -> Place(+7): {:?}",
            res.forecast
        );
    }

    #[test]
    fn benchmark_1000_games_crushes_greedy_and_beats_tactical_1ply() {
        // Release runs the full 1000 + 300 match benchmark (~6s); debug builds run a fast
        // deterministic 160 + 80 match slice (~5s) so `cargo test --workspace` stays snappy.
        let fast_cfg = SolverConfig {
            time_budget_ms: 0,
            max_depth: 3,
            max_nodes: if cfg!(debug_assertions) { 1_200 } else { 2_500 },
            swap_all_samples: 6,
            allow_swap_one_in_search: true,
        };

        let mut rng = 0x51a7_2026_beef_cafeu64;
        let games_greedy = if cfg!(debug_assertions) { 160 } else { 1000 };
        let mut wins_g = 0u32;
        let mut losses_g = 0u32;
        let mut draws_g = 0u32;
        let mut diff_sum_g = 0i64;

        for i in 0..games_greedy {
            let starter = (i % 2) as u8;
            let diff = play_match(
                &mut rng,
                starter,
                |s| solve(s, fast_cfg).best_move.unwrap().mv,
                greedy_bot_move,
            );
            diff_sum_g += diff as i64;
            if diff > 0 {
                wins_g += 1;
            } else if diff < 0 {
                losses_g += 1;
            } else {
                draws_g += 1;
            }
        }
        let win_rate_g = wins_g as f64 / (wins_g + losses_g).max(1) as f64;
        eprintln!(
            "[portau bench vs greedy] {games_greedy} games: W={wins_g} L={losses_g} D={draws_g} \
             winrate={:.1}% avg_diff={:+.2}",
            win_rate_g * 100.0,
            diff_sum_g as f64 / games_greedy as f64
        );
        assert!(
            win_rate_g >= 0.72,
            "expected >= 72% winrate vs greedy bot, got {:.1}% (W={wins_g} L={losses_g} D={draws_g})",
            win_rate_g * 100.0
        );

        let games_tac = if cfg!(debug_assertions) { 80 } else { 300 };
        let mut wins_t = 0u32;
        let mut losses_t = 0u32;
        let mut draws_t = 0u32;
        let mut diff_sum_t = 0i64;
        for i in 0..games_tac {
            let starter = (i % 2) as u8;
            let diff = play_match(
                &mut rng,
                starter,
                |s| solve(s, fast_cfg).best_move.unwrap().mv,
                tactical_1ply_bot_move,
            );
            diff_sum_t += diff as i64;
            if diff > 0 {
                wins_t += 1;
            } else if diff < 0 {
                losses_t += 1;
            } else {
                draws_t += 1;
            }
        }
        let win_rate_t = wins_t as f64 / (wins_t + losses_t).max(1) as f64;
        eprintln!(
            "[portau bench vs 1-ply tactical] {games_tac} games: W={wins_t} L={losses_t} D={draws_t} \
             winrate={:.1}% avg_diff={:+.2}",
            win_rate_t * 100.0,
            diff_sum_t as f64 / games_tac as f64
        );
        assert!(
            win_rate_t >= 0.62,
            "expected >= 62% winrate vs 1-ply tactical bot, got {:.1}% (W={wins_t} L={losses_t} D={draws_t})",
            win_rate_t * 100.0
        );
    }
}

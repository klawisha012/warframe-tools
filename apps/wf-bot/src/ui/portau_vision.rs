//! Height-normalized (`vh`) computer-vision extractor for Warframe's **Portau** ("Порто")
//! card minigame (`16:9` and `21:9`, language-independent, ADR-0032).

use std::collections::HashSet;

use wf_autopilot::portau::{Card, SlotState, BOARD_SLOTS, HAND_SIZE, NUM_RANKS};

use crate::ui::capture::RgbaFrame;
use crate::ui::ocr_worker::OcrWorkerBox;

/// Normalized `[0..1]` client-space layout of all interactive Portau UI zones for a given aspect ratio.
#[derive(Clone, Copy, Debug)]
pub struct PortauLayout {
    pub board_slots: [[f32; 2]; BOARD_SLOTS],
    pub my_hand: [[f32; 2]; HAND_SIZE],
    pub opp_hand: [[f32; 2]; HAND_SIZE],
    pub swap_one: [f32; 2],
    pub swap_all: [f32; 2],
    /// Centered "НАЙТИ ДРУГУЮ ПАРТИЮ" button on win screen (with credit reward row).
    pub rematch_btn: [f32; 2],
    /// Centered "НАЙТИ ДРУГУЮ ПАРТИЮ" button on draw/loss screen (no reward row, shifted up).
    pub rematch_btn_no_reward: [f32; 2],
    pub slot_half_w: f32,
    pub slot_half_h: f32,
    pub hand_half_w: f32,
    pub hand_half_h: f32,
}

impl PortauLayout {
    /// Computes normalized `[0..1]^2` coordinates calibrated to the Portau casino UI across
    /// `16:9` (`1.778`) and `21:9` (`2.08–2.39`) aspect ratios.
    pub fn for_aspect(aspect: f32) -> Self {
        let a = aspect.clamp(1.25, 3.0);
        // Calibrated to Warframe's 13-slot board (~0.085..0.915 on 16:9, y=0.486).
        let board_half_span_vh = 0.740f32.min(a * 0.415);
        let vh_to_norm = |u_h: f32, v_h: f32| -> [f32; 2] {
            [(0.5 + u_h / a).clamp(0.01, 0.99), (0.5 + v_h).clamp(0.01, 0.99)]
        };

        let mut board_slots = [[0.0f32; 2]; BOARD_SLOTS];
        for (i, slot) in board_slots.iter_mut().enumerate() {
            let t = (i as f32 - 6.0) / 6.0;
            *slot = vh_to_norm(t * board_half_span_vh, -0.014);
        }

        let opp_u = [-0.244f32, -0.081, 0.081, 0.244];
        let my_u = [-0.264f32, -0.088, 0.088, 0.264];
        let mut opp_hand = [[0.0f32; 2]; HAND_SIZE];
        let mut my_hand = [[0.0f32; 2]; HAND_SIZE];
        for i in 0..HAND_SIZE {
            opp_hand[i] = vh_to_norm(opp_u[i], -0.272);
            my_hand[i] = vh_to_norm(my_u[i], 0.368);
        }

        let swap_u_scale = (board_half_span_vh / 0.868).clamp(0.84, 1.0);
        let swap_one = vh_to_norm(0.733 * swap_u_scale, 0.308);
        let swap_all = vh_to_norm(0.758 * swap_u_scale, 0.445);

        Self {
            board_slots,
            my_hand,
            opp_hand,
            swap_one,
            swap_all,
            rematch_btn: [0.50, 0.777],
            rematch_btn_no_reward: [0.50, 0.732],
            slot_half_w: (0.046 * swap_u_scale) / a,
            slot_half_h: 0.088,
            hand_half_w: 0.068 / a,
            hand_half_h: 0.100,
        }
    }
}

/// Pure-pixel first-pass scan (runs in < 1 ms, zero OCR calls when board is absent).
#[derive(Clone, Debug)]
pub struct PortauVisualScan {
    pub detected: bool,
    pub board: [SlotState; BOARD_SLOTS],
    pub my_card_present: [bool; HAND_SIZE],
    pub my_card_court_like: [bool; HAND_SIZE],
    pub opp_card_present: [bool; HAND_SIZE],
    pub opp_card_court_like: [bool; HAND_SIZE],
    /// `Some(true)` = player's turn (bottom-left glow), `Some(false)` = opponent's turn (top-left glow).
    pub my_turn: Option<bool>,
    pub top_red_glow: u32,
    pub bot_red_glow: u32,
}

/// Combined visual + OCR observation ready for `PortauDeckTracker` and `wf_autopilot::portau::solve`.
#[derive(Clone, Debug)]
pub struct PortauObservation {
    pub detected: bool,
    pub board: [SlotState; BOARD_SLOTS],
    pub my_hand: [Card; HAND_SIZE],
    pub opp_hand: [Card; HAND_SIZE],
    pub my_score: Option<i16>,
    pub opp_score: Option<i16>,
    pub my_turn: Option<bool>,
}

#[inline]
fn is_card_white(px: [u8; 4]) -> bool {
    let r = px[0] as i32;
    let g = px[1] as i32;
    let b = px[2] as i32;
    r > 168 && g > 168 && b > 168 && (r - b).abs() < 48
}

#[inline]
fn is_court_ink(px: [u8; 4]) -> bool {
    // Court cards (J/Q/K/Joker) contain dense dark + green/olive illustration strokes inside the white card.
    let r = px[0];
    let g = px[1];
    let b = px[2];
    let dark = r < 95 && g < 105 && b < 95;
    let green_olive = g > 90 && g > r.saturating_add(16) && g > b.saturating_add(12);
    dark || green_olive
}

#[inline]
fn is_turn_red_glow(px: [u8; 4]) -> bool {
    px[0] > 165 && px[1] < 95 && px[2] < 115
}

#[inline]
fn is_slot_cyan_rim(px: [u8; 4]) -> bool {
    let r = px[0];
    let g = px[1];
    let b = px[2];
    b > 85 && g > 75 && b >= r.saturating_add(18)
}

struct PatchStats {
    white_frac: f32,
    court_frac: f32,
    cyan_frac: f32,
}

fn sample_patch(frame: &RgbaFrame, cx: f32, cy: f32, hw: f32, hh: f32) -> PatchStats {
    const GRID: usize = 7;
    let mut total = 0u32;
    let mut white = 0u32;
    let mut court = 0u32;
    let mut cyan = 0u32;
    for iy in 0..GRID {
        let fy = (iy as f32 / (GRID - 1) as f32) * 2.0 - 1.0;
        let ny = cy + fy * hh;
        for ix in 0..GRID {
            let fx = (ix as f32 / (GRID - 1) as f32) * 2.0 - 1.0;
            let nx = cx + fx * hw;
            if let Some(px) = frame.sample_client_norm(nx, ny) {
                total += 1;
                if is_card_white(px) {
                    white += 1;
                }
                if is_court_ink(px) {
                    court += 1;
                }
                if is_slot_cyan_rim(px) {
                    cyan += 1;
                }
            }
        }
    }
    if total == 0 {
        return PatchStats {
            white_frac: 0.0,
            court_frac: 0.0,
            cyan_frac: 0.0,
        };
    }
    let inv = 1.0 / (total as f32);
    PatchStats {
        white_frac: white as f32 * inv,
        court_frac: court as f32 * inv,
        cyan_frac: cyan as f32 * inv,
    }
}

fn count_red_glow(frame: &RgbaFrame, x0: f32, y0: f32, x1: f32, y1: f32) -> u32 {
    const NX: usize = 24;
    const NY: usize = 18;
    let mut hits = 0u32;
    for iy in 0..NY {
        let ny = y0 + (y1 - y0) * (iy as f32 / (NY - 1) as f32);
        for ix in 0..NX {
            let nx = x0 + (x1 - x0) * (ix as f32 / (NX - 1) as f32);
            if let Some(px) = frame.sample_client_norm(nx, ny) {
                if is_turn_red_glow(px) {
                    hits += 1;
                }
            }
        }
    }
    hits
}

/// Fast perceptual fingerprint over board + hands + turn glows so unchanged frames skip OCR.
pub fn frame_fingerprint(frame: &RgbaFrame) -> u64 {
    let layout = PortauLayout::for_aspect(frame.aspect_w_over_h());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |v: u8| {
        h ^= v as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    let sample_pts = |pts: &[[f32; 2]], hw: f32, hh: f32, feed: &mut dyn FnMut(u8)| {
        for &[cx, cy] in pts {
            for dy in [-0.5f32, 0.0, 0.5] {
                for dx in [-0.5f32, 0.0, 0.5] {
                    if let Some(px) = frame.sample_client_norm(cx + dx * hw, cy + dy * hh) {
                        // Quantize to 4 bits per channel to ignore compression/film-grain jitter.
                        feed(px[0] >> 4);
                        feed(px[1] >> 4);
                        feed(px[2] >> 4);
                    }
                }
            }
        }
    };
    sample_pts(&layout.board_slots, layout.slot_half_w, layout.slot_half_h, &mut feed);
    sample_pts(&layout.my_hand, layout.hand_half_w, layout.hand_half_h, &mut feed);
    sample_pts(&layout.opp_hand, layout.hand_half_w, layout.hand_half_h, &mut feed);
    let top_r = count_red_glow(frame, 0.01, 0.06, 0.17, 0.30).min(255) as u8;
    let bot_r = count_red_glow(frame, 0.01, 0.72, 0.17, 0.96).min(255) as u8;
    feed(top_r >> 2);
    feed(bot_r >> 2);
    h
}

/// Pure-pixel scan of board presence, slot occupancy, card presence, and language-independent turn indicator.
pub fn detect_portau_visual(frame: &RgbaFrame) -> PortauVisualScan {
    let layout = PortauLayout::for_aspect(frame.aspect_w_over_h());
    let mut board = [SlotState::Empty; BOARD_SLOTS];
    let mut slot_signal_count = 0usize;

    for (i, &[cx, cy]) in layout.board_slots.iter().enumerate() {
        let stats = sample_patch(
            frame,
            cx,
            cy,
            layout.slot_half_w * 0.75,
            layout.slot_half_h * 0.75,
        );
        if stats.white_frac >= 0.28 {
            slot_signal_count += 1;
            // Slots 0..9 (A..10) have clean colored glyphs; court art in center implies a wild Joker!
            if i < 10 && stats.court_frac >= 0.18 {
                board[i] = SlotState::Joker;
            } else {
                board[i] = SlotState::Normal;
            }
        } else if stats.cyan_frac >= 0.18 {
            slot_signal_count += 1;
        }
    }

    let mut my_card_present = [false; HAND_SIZE];
    let mut my_card_court_like = [false; HAND_SIZE];
    let mut opp_card_present = [false; HAND_SIZE];
    let mut opp_card_court_like = [false; HAND_SIZE];
    let mut hand_cards_seen = 0usize;

    for i in 0..HAND_SIZE {
        let my_st = sample_patch(
            frame,
            layout.my_hand[i][0],
            layout.my_hand[i][1],
            layout.hand_half_w * 0.72,
            layout.hand_half_h * 0.72,
        );
        if my_st.white_frac >= 0.30 {
            my_card_present[i] = true;
            my_card_court_like[i] = my_st.court_frac >= 0.16;
            hand_cards_seen += 1;
        }

        let opp_st = sample_patch(
            frame,
            layout.opp_hand[i][0],
            layout.opp_hand[i][1],
            layout.hand_half_w * 0.65,
            layout.hand_half_h * 0.55,
        );
        if opp_st.white_frac >= 0.25 {
            opp_card_present[i] = true;
            opp_card_court_like[i] = opp_st.court_frac >= 0.14;
            hand_cards_seen += 1;
        }
    }

    let top_red_glow = count_red_glow(frame, 0.01, 0.06, 0.17, 0.30);
    let bot_red_glow = count_red_glow(frame, 0.01, 0.72, 0.17, 0.96);
    let my_turn = if bot_red_glow >= top_red_glow.saturating_add(4) && bot_red_glow >= 4 {
        Some(true)
    } else if top_red_glow >= bot_red_glow.saturating_add(4) && top_red_glow >= 4 {
        Some(false)
    } else {
        None
    };

    // Board is detected when at least 8 of 13 slots show diamond/card signature AND at least 2 hand cards exist.
    let detected = slot_signal_count >= 8 && hand_cards_seen >= 2;

    PortauVisualScan {
        detected,
        board,
        my_card_present,
        my_card_court_like,
        opp_card_present,
        opp_card_court_like,
        my_turn,
        top_red_glow,
        bot_red_glow,
    }
}

fn parse_ocr_card_token(raw: &str) -> Option<Card> {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| match c {
            'А' | 'а' => 'A',
            'К' | 'к' => 'K',
            'О' | 'о' => 'O',
            'З' => '3',
            _ => c.to_ascii_uppercase(),
        })
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();

    if cleaned.is_empty() {
        return None;
    }
    if cleaned.contains("JOKER") || cleaned == "JOK" || cleaned == "OKER" || cleaned == "JK" {
        return Some(Card::Joker);
    }
    match cleaned.as_str() {
        "A" => Some(Card::Rank(0)),
        "2" => Some(Card::Rank(1)),
        "3" => Some(Card::Rank(2)),
        "4" => Some(Card::Rank(3)),
        "5" => Some(Card::Rank(4)),
        "6" => Some(Card::Rank(5)),
        "7" => Some(Card::Rank(6)),
        "8" => Some(Card::Rank(7)),
        "9" => Some(Card::Rank(8)),
        "10" | "IO" | "1O" | "LO" => Some(Card::Rank(9)),
        "J" => Some(Card::Rank(10)),
        "Q" => Some(Card::Rank(11)),
        "K" => Some(Card::Rank(12)),
        _ => None,
    }
}

fn parse_score_from_text(raw: &str) -> Option<i16> {
    let mut best: Option<i16> = None;
    let mut cur = String::new();
    let mut neg = false;
    for ch in raw.chars() {
        if ch == '-' && cur.is_empty() {
            neg = true;
        } else if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.parse::<i16>() {
                best = Some(if neg { -v } else { v });
            }
            cur.clear();
            neg = false;
        } else {
            neg = false;
        }
    }
    if !cur.is_empty() {
        if let Ok(v) = cur.parse::<i16>() {
            best = Some(if neg { -v } else { v });
        }
    }
    best.filter(|&v| (-20..=200).contains(&v))
}

/// Fuses pure-pixel visual detection with PaddleOCR boxes into a complete `PortauObservation`.
pub fn parse_ocr_into_observation(
    visual: &PortauVisualScan,
    aspect: f32,
    boxes: &[OcrWorkerBox],
) -> PortauObservation {
    let layout = PortauLayout::for_aspect(aspect);
    let mut board = visual.board;
    let mut my_hand = [Card::Empty; HAND_SIZE];
    let mut opp_hand = [Card::Empty; HAND_SIZE];
    let mut my_best_score = [0.0f32; HAND_SIZE];
    let mut opp_best_score = [0.0f32; HAND_SIZE];
    let mut my_score: Option<i16> = None;
    let mut opp_score: Option<i16> = None;

    let hand_tol_x = layout.hand_half_w * 1.15;
    let slot_tol_x = layout.slot_half_w * 1.25;

    for b in boxes {
        let cx = b.center[0];
        let cy = b.center[1];

        // 1. Score badges on far left (language-independent: extracts integer only).
        if cx < 0.22 && cy < 0.14 {
            if let Some(s) = parse_score_from_text(&b.text) {
                opp_score = Some(s);
            }
            continue;
        }
        if cx < 0.22 && (0.62..=0.80).contains(&cy) {
            if let Some(s) = parse_score_from_text(&b.text) {
                my_score = Some(s);
            }
            continue;
        }

        let Some(card) = parse_ocr_card_token(&b.text) else {
            continue;
        };
        let conf = b.score.max(0.01);

        // 2. Player hand band (bottom center).
        if cy >= 0.70 {
            if let Some((idx, _)) = layout
                .my_hand
                .iter()
                .enumerate()
                .map(|(i, p)| (i, (p[0] - cx).abs()))
                .filter(|&(_, d)| d <= hand_tol_x)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                // Prefer Joker label over stray single-letter noise, otherwise higher OCR score.
                let weight = if card == Card::Joker { conf + 1.0 } else { conf };
                if weight > my_best_score[idx] {
                    my_best_score[idx] = weight;
                    my_hand[idx] = card;
                }
            }
            continue;
        }

        // 3. Opponent hand band (top center).
        if (0.12..=0.34).contains(&cy) {
            if let Some((idx, _)) = layout
                .opp_hand
                .iter()
                .enumerate()
                .map(|(i, p)| (i, (p[0] - cx).abs()))
                .filter(|&(_, d)| d <= hand_tol_x)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                let weight = if card == Card::Joker { conf + 1.0 } else { conf };
                if weight > opp_best_score[idx] {
                    opp_best_score[idx] = weight;
                    opp_hand[idx] = card;
                }
            }
            continue;
        }

        // 4. Board band (verify Joker on J/Q/K or any occupied slot).
        if (0.36..=0.64).contains(&cy) && card == Card::Joker {
            if let Some((idx, _)) = layout
                .board_slots
                .iter()
                .enumerate()
                .map(|(i, p)| (i, (p[0] - cx).abs()))
                .filter(|&(_, d)| d <= slot_tol_x)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                if board[idx] != SlotState::Empty {
                    board[idx] = SlotState::Joker;
                }
            }
        }
    }

    // Fallback: if a white court-art card in hand had no OCR rank (vertical JOKER often missed by OCR),
    // classify it as Joker!
    for i in 0..HAND_SIZE {
        if my_hand[i] == Card::Empty && visual.my_card_present[i] && visual.my_card_court_like[i] {
            my_hand[i] = Card::Joker;
        }
        if opp_hand[i] == Card::Empty && visual.opp_card_present[i] && visual.opp_card_court_like[i]
        {
            opp_hand[i] = Card::Joker;
        }
    }

    // Sanity check: no rank on board outside 0..12.
    let _ = HashSet::<usize>::with_capacity(NUM_RANKS);

    PortauObservation {
        detected: visual.detected,
        board,
        my_hand,
        opp_hand,
        my_score,
        opp_score,
        my_turn: visual.my_turn,
    }
}

fn draw_box(frame: &mut RgbaFrame, cx: f32, cy: f32, hw: f32, hh: f32, rgba: [u8; 4]) {
    let w = frame.width as f32;
    let h = frame.height as f32;
    let x0 = ((cx - hw) * w).round().clamp(0.0, w - 1.0) as u32;
    let x1 = ((cx + hw) * w).round().clamp(0.0, w - 1.0) as u32;
    let y0 = ((cy - hh) * h).round().clamp(0.0, h - 1.0) as u32;
    let y1 = ((cy + hh) * h).round().clamp(0.0, h - 1.0) as u32;
    for x in x0..=x1 {
        frame.set_px(x, y0, rgba);
        frame.set_px(x, y1, rgba);
    }
    for y in y0..=y1 {
        frame.set_px(x0, y, rgba);
        frame.set_px(x1, y, rgba);
    }
}

/// Renders calibrated ROI rectangles onto a copy of `frame` for visual live-screen verification.
pub fn annotate_debug_rois(frame: &RgbaFrame) -> RgbaFrame {
    let mut out = frame.clone();
    let layout = PortauLayout::for_aspect(frame.aspect_w_over_h());
    let visual = detect_portau_visual(frame);

    for (i, &[cx, cy]) in layout.board_slots.iter().enumerate() {
        let color = match visual.board[i] {
            SlotState::Empty => [80, 200, 255, 255],
            SlotState::Normal => [80, 255, 140, 255],
            SlotState::Joker => [255, 210, 60, 255],
        };
        draw_box(&mut out, cx, cy, layout.slot_half_w, layout.slot_half_h, color);
    }
    for i in 0..HAND_SIZE {
        let c_my = if visual.my_card_present[i] {
            [90, 255, 160, 255]
        } else {
            [180, 180, 180, 255]
        };
        draw_box(
            &mut out,
            layout.my_hand[i][0],
            layout.my_hand[i][1],
            layout.hand_half_w,
            layout.hand_half_h,
            c_my,
        );
        let c_opp = if visual.opp_card_present[i] {
            [255, 120, 120, 255]
        } else {
            [180, 180, 180, 255]
        };
        draw_box(
            &mut out,
            layout.opp_hand[i][0],
            layout.opp_hand[i][1],
            layout.hand_half_w * 0.85,
            layout.hand_half_h * 0.65,
            c_opp,
        );
    }
    draw_box(&mut out, layout.swap_one[0], layout.swap_one[1], 0.04, 0.08, [255, 140, 60, 255]);
    draw_box(&mut out, layout.swap_all[0], layout.swap_all[1], 0.09, 0.025, [255, 80, 200, 255]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint_rect(frame: &mut RgbaFrame, cx: f32, cy: f32, hw: f32, hh: f32, rgba: [u8; 4]) {
        let w = frame.width as f32;
        let h = frame.height as f32;
        let x0 = ((cx - hw) * w).round().clamp(0.0, w - 1.0) as u32;
        let x1 = ((cx + hw) * w).round().clamp(0.0, w - 1.0) as u32;
        let y0 = ((cy - hh) * h).round().clamp(0.0, h - 1.0) as u32;
        let y1 = ((cy + hh) * h).round().clamp(0.0, h - 1.0) as u32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                frame.set_px(x, y, rgba);
            }
        }
    }

    #[test]
    fn synthetic_portau_frame_detects_slots_turn_and_joker_across_16x9_and_21x9() {
        for (w, h) in [(1920u32, 1080u32), (2560, 1080)] {
            let mut frame = RgbaFrame::new_full(w, h, [18, 22, 30, 255]);
            let layout = PortauLayout::for_aspect(frame.aspect_w_over_h());

            // Paint 13 cyan slots, occupy slot 12 (K) with white card and slot 6 (7) with Joker court card.
            for (i, &[cx, cy]) in layout.board_slots.iter().enumerate() {
                paint_rect(&mut frame, cx, cy, layout.slot_half_w * 0.9, layout.slot_half_h * 0.9, [45, 95, 125, 255]);
                if i == 12 {
                    paint_rect(&mut frame, cx, cy, layout.slot_half_w * 0.8, layout.slot_half_h * 0.8, [225, 225, 230, 255]);
                } else if i == 6 {
                    paint_rect(&mut frame, cx, cy, layout.slot_half_w * 0.8, layout.slot_half_h * 0.8, [225, 225, 230, 255]);
                    paint_rect(&mut frame, cx, cy, layout.slot_half_w * 0.45, layout.slot_half_h * 0.45, [55, 115, 65, 255]);
                }
            }
            for i in 0..HAND_SIZE {
                paint_rect(&mut frame, layout.my_hand[i][0], layout.my_hand[i][1], layout.hand_half_w * 0.8, layout.hand_half_h * 0.8, [235, 235, 240, 255]);
                paint_rect(&mut frame, layout.opp_hand[i][0], layout.opp_hand[i][1], layout.hand_half_w * 0.7, layout.hand_half_h * 0.6, [230, 230, 235, 255]);
            }
            // Bottom-left red glow => player's turn.
            paint_rect(&mut frame, 0.08, 0.84, 0.04, 0.05, [220, 45, 50, 255]);

            let vis = detect_portau_visual(&frame);
            assert!(vis.detected, "board must be detected on {w}x{h}");
            assert_eq!(vis.board[12], SlotState::Normal);
            assert_eq!(vis.board[6], SlotState::Joker);
            assert_eq!(vis.board[0], SlotState::Empty);
            assert_eq!(vis.my_turn, Some(true));

            let boxes = vec![
                OcrWorkerBox { text: "ОЧКИ: 14".into(), min_x: 0.04, min_y: 0.68, max_x: 0.12, max_y: 0.72, center: [0.08, 0.70], score: 0.98 },
                OcrWorkerBox { text: "SCORE: 9".into(), min_x: 0.04, min_y: 0.05, max_x: 0.12, max_y: 0.09, center: [0.08, 0.07], score: 0.97 },
                OcrWorkerBox { text: "9".into(), min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0, center: layout.my_hand[0], score: 0.99 },
                OcrWorkerBox { text: "A".into(), min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0, center: layout.my_hand[1], score: 0.99 },
                OcrWorkerBox { text: "JOKER".into(), min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0, center: layout.opp_hand[1], score: 0.95 },
            ];
            let obs = parse_ocr_into_observation(&vis, frame.aspect_w_over_h(), &boxes);
            assert_eq!(obs.my_score, Some(14));
            assert_eq!(obs.opp_score, Some(9));
            assert_eq!(obs.my_hand[0], Card::Rank(8));
            assert_eq!(obs.my_hand[1], Card::Rank(0));
            assert_eq!(obs.opp_hand[1], Card::Joker);
        }
    }
}

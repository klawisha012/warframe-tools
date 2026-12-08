//! On-demand client-rect normalized window cropper and pure pixel feature extractors for
//! console puzzles (`Grineer`, `Corpus`) and `EndlessVote` modals (#66).
//!
//! Zero cost (`0` Win32/GDI calls) during normal 3D gameplay (`UiModalState::None`).
#![allow(dead_code)]

use std::f32::consts::{PI, TAU};

use wf_autopilot::minigames::{
    angular_diff_rad, GrineerObservation, GrineerPin, CORPUS_HEX_PITCH_H,
};
use wf_proto::{HackFaction, UiModalState};

pub use crate::ui::capture::{
    capture_client_roi, capture_rect_roi, capture_screen_region, find_warframe_window,
    gdi_capture_count, NormRect, RgbaFrame,
};

/// Returns the tight normalized ROI to capture for `modal`, or `None` when `UiModalState::None`
/// so normal 3D gameplay incurs literally zero GDI calls.
pub fn modal_roi(modal: UiModalState) -> Option<NormRect> {
    match modal {
        UiModalState::None => None,
        UiModalState::ConsoleHack { .. } => Some(NormRect {
            min_x: 0.20,
            min_y: 0.12,
            max_x: 0.80,
            max_y: 0.88,
        }),
        UiModalState::EndlessVote { .. } => Some(NormRect {
            min_x: 0.10,
            min_y: 0.30,
            max_x: 0.90,
            max_y: 0.72,
        }),
        UiModalState::HubBountyBoard { .. } => Some(NormRect {
            min_x: 0.08,
            min_y: 0.12,
            max_x: 0.92,
            max_y: 0.88,
        }),
    }
}

// ── Pure `&RgbaFrame` Feature Extractors ─────────────────────────────────────────────────────────

#[inline]
fn signal_v(rgba: [u8; 4]) -> f32 {
    let max_c = rgba[0].max(rgba[1]).max(rgba[2]) as f32 / 255.0;
    let luma = (0.299 * rgba[0] as f32 + 0.587 * rgba[1] as f32 + 0.114 * rgba[2] as f32) / 255.0;
    0.6 * max_c + 0.4 * luma
}

#[inline]
fn sample_vh_v(frame: &RgbaFrame, u_h: f32, v_h: f32) -> Option<f32> {
    frame.sample_centered_vh(u_h, v_h).map(signal_v)
}

/// Extracts Grineer/Orokin rotor needle angle, angular velocity, and toggled/untoggled radial pins
/// from a full or cropped `RgbaFrame` across arbitrary `16:9` / `21:9` resolutions.
pub fn extract_grineer_observation(
    frame: &RgbaFrame,
    prev_needle: Option<(f32, f32)>,
    latency_comp_s: f32,
) -> Option<GrineerObservation> {
    const N_ANG: usize = 360;
    const NEEDLE_RADII: [f32; 4] = [0.228, 0.238, 0.248, 0.258];
    const INNER_PIN_RADII: [f32; 3] = [0.122, 0.133, 0.144];
    const OUTER_PIN_RADII: [f32; 3] = [0.172, 0.183, 0.194];

    // Estimate dark modal backdrop near hub center and outside the wheel.
    let mut bg_sum = 0.0f32;
    let mut bg_cnt = 0u32;
    for k in 0..16 {
        let th = (k as f32) * (TAU / 16.0);
        let (s, c) = th.sin_cos();
        for r in [0.035f32, 0.310f32] {
            if let Some(v) = sample_vh_v(frame, r * c, r * s) {
                bg_sum += v;
                bg_cnt += 1;
            }
        }
    }
    if bg_cnt == 0 {
        return None;
    }
    let bg_v = bg_sum / (bg_cnt as f32);

    let mut needle_ring = [0.0f32; N_ANG];
    let mut inner_ring = [0.0f32; N_ANG];
    let mut outer_ring = [0.0f32; N_ANG];

    for i in 0..N_ANG {
        let th = -PI + (i as f32) * (TAU / N_ANG as f32);
        let (s, c) = th.sin_cos();

        let mut ns = 0.0f32;
        for r in NEEDLE_RADII {
            ns += sample_vh_v(frame, r * c, r * s)?;
        }
        needle_ring[i] = ns / (NEEDLE_RADII.len() as f32) - bg_v;

        let mut ins = 0.0f32;
        for r in INNER_PIN_RADII {
            ins += sample_vh_v(frame, r * c, r * s)?;
        }
        inner_ring[i] = ins / (INNER_PIN_RADII.len() as f32) - bg_v;

        let mut outs = 0.0f32;
        for r in OUTER_PIN_RADII {
            outs += sample_vh_v(frame, r * c, r * s)?;
        }
        outer_ring[i] = outs / (OUTER_PIN_RADII.len() as f32) - bg_v;
    }

    // 1. Needle angle via circular centroid around global peak.
    let (best_idx, &best_needle) = needle_ring
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())?;
    if best_needle < 0.30 {
        return None;
    }

    let mut n_cos = 0.0f32;
    let mut n_sin = 0.0f32;
    for delta in -12i32..=12i32 {
        let idx = (best_idx as i32 + delta).rem_euclid(N_ANG as i32) as usize;
        let w = (needle_ring[idx] - 0.22).max(0.0);
        if w > 0.0 {
            let th = -PI + (idx as f32) * (TAU / N_ANG as f32);
            let (s, c) = th.sin_cos();
            n_cos += c * w;
            n_sin += s * w;
        }
    }
    if n_cos.hypot(n_sin) < 1e-4 {
        return None;
    }
    let needle_angle_rad = n_sin.atan2(n_cos);

    // 2. Pin clusters along combined inner/outer pin rings, starting at an inactive gap so circular
    //    wrap-around never splits a pin in half.
    let mut active = [false; N_ANG];
    for i in 0..N_ANG {
        active[i] = inner_ring[i].max(outer_ring[i]) > 0.25;
    }
    let gap_idx = active.iter().position(|&a| !a)?;

    let mut pins = Vec::with_capacity(8);
    let mut offset = 1usize;
    while offset <= N_ANG {
        let idx = (gap_idx + offset) % N_ANG;
        if !active[idx] {
            offset += 1;
            continue;
        }
        let mut p_cos = 0.0f32;
        let mut p_sin = 0.0f32;
        let mut in_sum = 0.0f32;
        let mut out_sum = 0.0f32;
        let mut width = 0usize;

        while offset <= N_ANG {
            let k = (gap_idx + offset) % N_ANG;
            if !active[k] {
                break;
            }
            let strength = inner_ring[k].max(outer_ring[k]);
            let th = -PI + (k as f32) * (TAU / N_ANG as f32);
            let (s, c) = th.sin_cos();
            p_cos += c * strength;
            p_sin += s * strength;
            in_sum += inner_ring[k].max(0.0);
            out_sum += outer_ring[k].max(0.0);
            width += 1;
            offset += 1;
        }

        if (2..=32).contains(&width) && p_cos.hypot(p_sin) > 1e-4 {
            pins.push(GrineerPin {
                angle_rad: p_sin.atan2(p_cos),
                toggled: in_sum > out_sum,
            });
        }
    }

    if !(1..=8).contains(&pins.len()) {
        return None;
    }
    pins.sort_by(|a, b| a.angle_rad.partial_cmp(&b.angle_rad).unwrap());

    let angular_vel_rad_s = match prev_needle {
        Some((prev_ang, dt_s)) if prev_ang.is_finite() && dt_s.is_finite() && dt_s > 1e-4 => {
            angular_diff_rad(needle_angle_rad, prev_ang) / dt_s
        }
        _ => 0.0,
    };

    Some(GrineerObservation {
        needle_angle_rad,
        angular_vel_rad_s,
        pins,
        latency_comp_s,
    })
}

/// Extracted 7-tile Corpus 6-bit edge masks plus client-normalized click centers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorpusHexExtraction {
    pub masks: [u8; 7],
    pub centers: [[f32; 2]; 7],
}

/// Extracts the 7-hexagon Corpus edge masks (`0` = center, `1..=6` = clockwise outer ring) and
/// aspect-accurate client-normalized tile centers from `frame`.
pub fn extract_corpus_hex_masks(frame: &RgbaFrame) -> Option<CorpusHexExtraction> {
    const SPOKE_RADII: [f32; 5] = [0.028, 0.039, 0.050, 0.061, 0.072];
    const BG_CORNER_RADIUS: f32 = 0.052;

    let mut tile_vh = [[0.0f32, 0.0f32]; 7];
    for k in 1..=6 {
        let th = -0.5 * PI + ((k - 1) as f32) * (PI / 3.0);
        let (s, c) = th.sin_cos();
        tile_vh[k] = [CORPUS_HEX_PITCH_H * c, CORPUS_HEX_PITCH_H * s];
    }

    let mut masks = [0u8; 7];
    let mut centers = [[0.5f32, 0.5f32]; 7];

    for (t, &[cu, cv]) in tile_vh.iter().enumerate() {
        centers[t] = frame.centered_vh_to_client_norm(cu, cv);

        // Off-spoke baseline sampled toward the 6 hexagon vertices (`theta_d + 30 deg`).
        let mut bg_sum = 0.0f32;
        for d in 0..6 {
            let corner_th = -0.5 * PI + (d as f32) * (PI / 3.0) + (PI / 6.0);
            let (s, c) = corner_th.sin_cos();
            bg_sum += sample_vh_v(frame, cu + BG_CORNER_RADIUS * c, cv + BG_CORNER_RADIUS * s)?;
        }
        let local_bg = bg_sum / 6.0;

        let mut mask = 0u8;
        for d in 0..6u8 {
            let spoke_th = -0.5 * PI + (d as f32) * (PI / 3.0);
            let (s, c) = spoke_th.sin_cos();
            let mut spoke_sum = 0.0f32;
            for r in SPOKE_RADII {
                spoke_sum += sample_vh_v(frame, cu + r * c, cv + r * s)?;
            }
            let spoke_avg = spoke_sum / (SPOKE_RADII.len() as f32);
            if spoke_avg > local_bg + 0.22 {
                mask |= 1 << d;
            }
        }
        masks[t] = mask;
    }

    if masks.iter().all(|&m| m == 0) {
        return None;
    }

    Some(CorpusHexExtraction { masks, centers })
}

/// Detected client-normalized `[norm_x, norm_y]` click centers for Endless mission rotation votes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndlessVoteButtons {
    pub extract_norm: [f32; 2],
    pub continue_norm: [f32; 2],
}

/// Detects the left (`Extract / Leave`) and right (`Continue / Battle`) choice buttons on
/// `UiModalState::EndlessVote` frames across `16:9` and `21:9` aspect ratios.
pub fn detect_endless_vote_buttons(frame: &RgbaFrame) -> Option<EndlessVoteButtons> {
    // Baseline sampled in the central gap between buttons and below them.
    let mut bg_sum = 0.0f32;
    let mut bg_cnt = 0u32;
    for u in [-0.05f32, 0.0, 0.05] {
        for v in [-0.02f32, 0.02, 0.06, 0.20] {
            if let Some(val) = sample_vh_v(frame, u, v) {
                bg_sum += val;
                bg_cnt += 1;
            }
        }
    }
    if bg_cnt == 0 {
        return None;
    }
    let bg_v = bg_sum / (bg_cnt as f32);

    let scan_panel = |u_lo: f32, u_hi: f32| -> Option<([f32; 2], f32)> {
        const NX: usize = 24;
        const NY: usize = 14;
        let mut sum_u = 0.0f32;
        let mut sum_v = 0.0f32;
        let mut sum_w = 0.0f32;
        let mut bright_sum = 0.0f32;
        let mut active_cnt = 0usize;

        for iy in 0..NY {
            let v_h = -0.07 + (iy as f32 + 0.5) / (NY as f32) * 0.18;
            for ix in 0..NX {
                let u_h = u_lo + (ix as f32 + 0.5) / (NX as f32) * (u_hi - u_lo);
                let val = sample_vh_v(frame, u_h, v_h)?;
                let w = val - (bg_v + 0.22);
                if w > 0.0 {
                    sum_u += u_h * w;
                    sum_v += v_h * w;
                    sum_w += w;
                    bright_sum += val;
                    active_cnt += 1;
                }
            }
        }
        if active_cnt < 24 || sum_w < 1e-3 {
            return None;
        }
        let cu = sum_u / sum_w;
        let cv = sum_v / sum_w;
        Some((
            frame.centered_vh_to_client_norm(cu, cv),
            bright_sum / (active_cnt as f32),
        ))
    };

    let (extract_norm, left_bright) = scan_panel(-0.48, -0.18)?;
    let (continue_norm, right_bright) = scan_panel(0.18, 0.48)?;

    if bg_v + 0.15 >= left_bright || bg_v + 0.15 >= right_bright {
        return None;
    }

    Some(EndlessVoteButtons {
        extract_norm,
        continue_norm,
    })
}

/// Extracts glowing golden/amber Narmer console nodes (`8` radial slots) from a captured ROI.
pub fn extract_narmer_observation(
    frame: &RgbaFrame,
) -> Option<wf_autopilot::minigames::NarmerObservation> {
    const SLOTS: usize = 8;
    const RING_R_H: f32 = 0.22;
    let mut nodes = Vec::new();
    let mut bg_sum = 0.0f32;
    for k in 0..SLOTS {
        let ang = (k as f32) * std::f32::consts::TAU / (SLOTS as f32);
        if let Some(bg) = frame.sample_centered_vh(ang.sin() * 0.11, -ang.cos() * 0.11) {
            bg_sum += (bg[0] as f32 + bg[1] as f32 + bg[2] as f32) / 3.0;
        }
    }
    let bg_avg = bg_sum / SLOTS as f32;
    if !(2.0..=235.0).contains(&bg_avg) {
        return None;
    }

    for k in 0..SLOTS {
        let ang = (k as f32) * std::f32::consts::TAU / (SLOTS as f32);
        let u_h = ang.sin() * RING_R_H;
        let v_h = -ang.cos() * RING_R_H;
        let Some(px) = frame.sample_centered_vh(u_h, v_h) else {
            continue;
        };
        let lum = (px[0] as f32 * 0.35 + px[1] as f32 * 0.45 + px[2] as f32 * 0.20) - bg_avg;
        let warm = (px[0] as i32 - px[2] as i32) >= 28;
        if lum >= 38.0 && warm {
            let [nx, ny] = frame.centered_vh_to_client_norm(u_h, v_h);
            let connected = px[1] >= 210 && px[2] >= 140;
            nodes.push(wf_autopilot::minigames::NarmerNode {
                norm_x: nx,
                norm_y: ny,
                connected,
            });
        }
    }
    if nodes.is_empty() {
        return None;
    }
    Some(wf_autopilot::minigames::NarmerObservation {
        cursor_norm: None,
        mirrored: true,
        nodes,
        align_tol: 0.025,
    })
}

/// High-level output from on-demand modal vision polling.
#[derive(Clone, Debug, PartialEq)]
pub enum ModalVisionResult {
    Grineer(GrineerObservation),
    Corpus(CorpusHexExtraction),
    Narmer(wf_autopilot::minigames::NarmerObservation),
    EndlessVote(EndlessVoteButtons),
}

/// Polls live window vision **strictly on demand**: returns `None` immediately with `0` Win32/GDI
/// calls whenever `modal == UiModalState::None`.
pub fn poll_modal_vision(
    modal: UiModalState,
    hwnd: isize,
    prev_grineer_needle: Option<(f32, f32)>,
    latency_comp_s: f32,
) -> Option<ModalVisionResult> {
    let roi = modal_roi(modal)?;
    let frame = capture_client_roi(hwnd, roi).ok()?;
    analyze_modal_frame(modal, &frame, prev_grineer_needle, latency_comp_s)
}

/// Pure modal dispatcher over an already-captured `RgbaFrame`.
pub fn analyze_modal_frame(
    modal: UiModalState,
    frame: &RgbaFrame,
    prev_grineer_needle: Option<(f32, f32)>,
    latency_comp_s: f32,
) -> Option<ModalVisionResult> {
    match modal {
        UiModalState::None | UiModalState::HubBountyBoard { .. } => None,
        UiModalState::EndlessVote { .. } => {
            detect_endless_vote_buttons(frame).map(ModalVisionResult::EndlessVote)
        }
        UiModalState::ConsoleHack { faction, .. } => match faction {
            HackFaction::Grineer => {
                extract_grineer_observation(frame, prev_grineer_needle, latency_comp_s)
                    .map(ModalVisionResult::Grineer)
            }
            HackFaction::Corpus => {
                extract_corpus_hex_masks(frame).map(ModalVisionResult::Corpus)
            }
            HackFaction::Unknown => extract_corpus_hex_masks(frame)
                .map(ModalVisionResult::Corpus)
                .or_else(|| {
                    extract_grineer_observation(frame, prev_grineer_needle, latency_comp_s)
                        .map(ModalVisionResult::Grineer)
                }),
            HackFaction::Narmer => {
                extract_narmer_observation(frame).map(ModalVisionResult::Narmer)
            }
        },
    }
}

// ── Universal Star Chart / Menu UI Vision (PaddleOCR PP-OCRv5, zero hardcoded coordinates) ───────

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct OcrTextBox {
    pub text: String,
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub center: [f32; 2],
    pub score: f32,
}

fn fold_homoglyph(c: char) -> char {
    match c {
        'а' => 'a',
        'в' => 'b',
        'е' | 'ё' => 'e',
        'к' => 'k',
        'м' => 'm',
        'н' => 'h',
        'о' => 'o',
        'р' => 'p',
        'с' => 'c',
        'т' => 't',
        'у' => 'y',
        'х' => 'x',
        _ => c,
    }
}

fn normalize_ui_token(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect();
    cleaned
        .split_whitespace()
        .map(|word| {
            let has_alpha = word.chars().any(char::is_alphabetic);
            word.chars()
                .map(|c| match c {
                    '3' if has_alpha => 'з',
                    _ => fold_homoglyph(c),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn edit_distance(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut cur = vec![0usize; bv.len() + 1];
    for (i, &ca) in av.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in bv.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[bv.len()]
}

/// Finds the best matching OCR label among `boxes` for any of `aliases` (case-insensitive,
/// homoglyph-folded, exact token > substring > bounded Levenshtein fuzzy match).
pub fn find_ui_label(boxes: &[OcrTextBox], aliases: &[&str]) -> Option<OcrTextBox> {
    let norm_aliases: Vec<(String, Option<String>)> = aliases
        .iter()
        .map(|a| normalize_ui_token(a))
        .filter(|a| !a.is_empty())
        .map(|a| {
            let compact = a.contains(' ').then(|| a.replace(' ', ""));
            (a, compact)
        })
        .collect();
    if norm_aliases.is_empty() {
        return None;
    }

    let mut best: Option<(u8, usize, &OcrTextBox)> = None;
    for b in boxes {
        let nb = normalize_ui_token(&b.text);
        if nb.is_empty() {
            continue;
        }
        let nb_compact = nb.replace(' ', "");
        let words: Vec<&str> = nb.split_whitespace().collect();
        for (alias, alias_compact) in &norm_aliases {
            let a_len = alias.chars().count();
            let candidate = if nb == *alias
                || words.iter().any(|w| *w == alias.as_str())
                || alias_compact.as_deref().is_some_and(|ac| nb_compact == ac)
            {
                Some((0u8, 0usize))
            } else if a_len >= 4 && nb.contains(alias.as_str()) {
                Some((1u8, nb.chars().count().saturating_sub(a_len)))
            } else if let Some(ac) = alias_compact
                .as_deref()
                .filter(|ac| ac.chars().count() >= 4 && nb_compact.contains(*ac))
            {
                Some((
                    1u8,
                    nb_compact
                        .chars()
                        .count()
                        .saturating_sub(ac.chars().count()),
                ))
            } else {
                let max_d = if a_len >= 8 {
                    2
                } else if a_len >= 4 {
                    1
                } else {
                    0
                };
                if max_d > 0 {
                    let d_line = edit_distance(&nb, alias);
                    let d_word = words
                        .iter()
                        .map(|w| edit_distance(w, alias))
                        .min()
                        .unwrap_or(usize::MAX);
                    let d_compact = alias_compact
                        .as_deref()
                        .map(|ac| edit_distance(&nb_compact, ac))
                        .unwrap_or(usize::MAX);
                    let d = d_line.min(d_word).min(d_compact);
                    (d <= max_d).then_some((2u8, d))
                } else {
                    None
                }
            };
            if let Some((tier, penalty)) = candidate {
                let better = best.is_none_or(|(bt, bp, _)| (tier, penalty) < (bt, bp));
                if better {
                    best = Some((tier, penalty, b));
                }
            }
        }
    }
    best.map(|(_, _, b)| b.clone())
}

const PLANET_ALIASES: &[(&[&str], &[&str])] = &[
    (&["void", "бездна"], &["БЕЗДНА", "VOID"]),
    (&["earth", "земля"], &["ЗЕМЛЯ", "EARTH"]),
    (&["venus", "венера"], &["ВЕНЕРА", "VENUS"]),
    (&["mercury", "меркурий"], &["МЕРКУРИЙ", "MERCURY"]),
    (&["mars", "марс"], &["МАРС", "MARS"]),
    (&["phobos", "фобос"], &["ФОБОС", "PHOBOS"]),
    (&["ceres", "церера"], &["ЦЕРЕРА", "CERES"]),
    (&["jupiter", "юпитер"], &["ЮПИТЕР", "JUPITER"]),
    (&["europa", "европа"], &["ЕВРОПА", "EUROPA"]),
    (&["saturn", "сатурн"], &["САТУРН", "SATURN"]),
    (&["uranus", "уран"], &["УРАН", "URANUS"]),
    (&["neptune", "нептун"], &["НЕПТУН", "NEPTUNE"]),
    (&["pluto", "плутон"], &["ПЛУТОН", "PLUTO"]),
    (&["sedna", "седна"], &["СЕДНА", "SEDNA"]),
    (&["eris", "эрида"], &["ЭРИДА", "ERIS"]),
    (&["deimos", "деймос"], &["ДЕЙМОС", "DEIMOS"]),
    (&["lua", "луа"], &["ЛУА", "LUA"]),
    (&["kuva", "крепость кувы"], &["КРЕПОСТЬ КУВЫ", "KUVA FORTRESS"]),
    (&["zariman", "зариман"], &["ЗАРИМАН", "ZARIMAN"]),
];

const KNOWN_NODE_PLANETS: &[(&str, &str)] = &[
    ("ukko", "void"), ("hepit", "void"), ("mot", "void"), ("oxomoco", "void"),
    ("marduk", "void"), ("taranis", "void"), ("teshub", "void"), ("ani", "void"),
    ("stribog", "void"), ("tiwaz", "void"), ("aten", "void"), ("mithra", "void"), ("belenus", "void"),
    ("mantle", "earth"), ("e prime", "earth"), ("mariana", "earth"), ("pacific", "earth"), ("gaia", "earth"),
    ("hydron", "sedna"), ("adaro", "sedna"), ("kappa", "sedna"), ("rusalka", "sedna"),
    ("cassini", "saturn"), ("helen", "saturn"), ("telesto", "saturn"), ("titan", "saturn"),
    ("apollo", "lua"), ("copernicus", "lua"), ("pavlov", "lua"), ("yuvarium", "lua"), ("circulus", "lua"),
    ("seimeni", "ceres"), ("gabii", "ceres"), ("lex", "ceres"), ("nuovo", "ceres"),
    ("olympus", "mars"), ("ares", "mars"), ("ara", "mars"), ("augustus", "mars"),
    ("io", "jupiter"), ("themisto", "jupiter"), ("elara", "jupiter"), ("ananke", "jupiter"),
    ("laomedeia", "neptune"), ("despina", "neptune"), ("triton", "neptune"),
    ("hieracon", "pluto"), ("hydra", "pluto"), ("oceanum", "pluto"),
    ("ophelia", "uranus"), ("umbriel", "uranus"), ("titania", "uranus"),
    ("ishtar", "venus"), ("venera", "venus"), ("kiliken", "venus"),
    ("termina", "mercury"), ("apollodorus", "mercury"), ("m prime", "mercury"),
    ("magnacidium", "deimos"), ("horend", "deimos"), ("terrorem", "deimos"),
];

/// Resolves `"planet/node"` (in EN or RU) or bare `"node"` into `(planet_ocr_aliases, node_label)`.
pub fn resolve_mission_planet(mission: &str) -> (Option<Vec<String>>, String) {
    let trimmed = mission.trim();
    let lookup_planet = |key: &str| -> Option<Vec<String>> {
        let nk = normalize_ui_token(key);
        for &(keys, labels) in PLANET_ALIASES {
            if keys.iter().any(|k| normalize_ui_token(k) == nk) {
                return Some(labels.iter().map(|s| (*s).to_owned()).collect());
            }
        }
        (!nk.is_empty()).then(|| vec![key.trim().to_owned()])
    };

    if let Some((planet_raw, node_raw)) = trimmed.split_once('/').or_else(|| trimmed.split_once(':')) {
        return (lookup_planet(planet_raw), node_raw.trim().to_owned());
    }

    let n_node = normalize_ui_token(trimmed);
    let planet = KNOWN_NODE_PLANETS
        .iter()
        .find(|(n, _)| normalize_ui_token(n) == n_node)
        .and_then(|(_, p)| lookup_planet(p));
    (planet, trimmed.to_owned())
}

/// Tight client-normalized ROI around the center crosshair for Incarnon full-charge detection.
pub const INCARNON_RETICLE_ROI: NormRect = NormRect {
    min_x: 0.44,
    min_y: 0.44,
    max_x: 0.56,
    max_y: 0.58,
};

/// Visual state of an Incarnon weapon reticle beneath the crosshair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncarnonReticleState {
    NotReady,
    /// Full white bottom charge arc (`dy 25..=39`) + cyan ready chevron below (`dy 40..=54`),
    /// with no cyan fill inside the bar itself.
    Ready,
    /// Active Incarnon form: the bottom gauge bar itself (`dy 25..=39`) is cyan.
    Active,
}

/// Classifies the Incarnon reticle gauge beneath the crosshair across 16:9 / 21:9 and 720p..4K via `vh`.
///
/// Separating the gauge bar (`dy 25..=39`) from the ready chevron (`dy 40..=54`) prevents active
/// Incarnon form (cyan bar) from ever matching `Ready` even over bright white backgrounds.
pub fn classify_incarnon_reticle(frame: &RgbaFrame) -> IncarnonReticleState {
    #[inline]
    fn is_white(rgba: [u8; 4]) -> bool {
        let [r, g, b, _] = rgba;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        r >= 195 && g >= 195 && b >= 195 && (max_c - min_c) <= 50
    }
    #[inline]
    fn is_incarnon_cyan(rgba: [u8; 4]) -> bool {
        let [r, g, b, _] = rgba;
        g >= 105 && b >= 90 && g.min(b).saturating_sub(r) >= 28
    }

    const INV_1080: f32 = 1.0 / 1080.0;
    let mut bar_left_white = 0u32;
    let mut bar_mid_white = 0u32;
    let mut bar_right_white = 0u32;
    let mut bar_cyan = 0u32;
    let mut bar_wing_cyan = 0u32;
    let mut chev_cyan = 0u32;
    let mut outer_cyan = 0u32;
    let mut outer_white = 0u32;

    for dy in 22..=54i32 {
        let v_h = dy as f32 * INV_1080;
        for dx in -56..=56i32 {
            let Some(px) = frame.sample_centered_vh(dx as f32 * INV_1080, v_h) else {
                continue;
            };
            let white = is_white(px);
            let cyan = is_incarnon_cyan(px);
            if (25..=38).contains(&dy) {
                if (-40..=-14).contains(&dx) {
                    if white {
                        bar_left_white += 1;
                    }
                    if cyan {
                        bar_cyan += 1;
                        bar_wing_cyan += 1;
                    }
                } else if (14..=40).contains(&dx) {
                    if white {
                        bar_right_white += 1;
                    }
                    if cyan {
                        bar_cyan += 1;
                        bar_wing_cyan += 1;
                    }
                } else if (-13..=13).contains(&dx) {
                    if white {
                        bar_mid_white += 1;
                    }
                    if cyan {
                        bar_cyan += 1;
                    }
                }
            } else if (40..=54).contains(&dy) && (-16..=16).contains(&dx) && cyan {
                chev_cyan += 1;
            }
            if dx <= -44 || dx >= 44 {
                if cyan {
                    outer_cyan += 1;
                }
                if white {
                    outer_white += 1;
                }
            }
        }
    }

    if outer_cyan >= 90 {
        return IncarnonReticleState::NotReady;
    }
    if bar_cyan >= 24 || bar_wing_cyan >= 16 {
        return IncarnonReticleState::Active;
    }
    if bar_left_white >= 20
        && bar_right_white >= 20
        && bar_mid_white >= 24
        && chev_cyan >= 12
        && bar_cyan < 20
        && outer_white < 740
    {
        IncarnonReticleState::Ready
    } else {
        IncarnonReticleState::NotReady
    }
}

/// Convenience wrapper returning `true` iff the reticle is in `IncarnonReticleState::Ready`.
pub fn detect_incarnon_full_charge(frame: &RgbaFrame) -> bool {
    classify_incarnon_reticle(frame) == IncarnonReticleState::Ready
}

#[cfg(test)]
mod tests {
    use super::*;
    use wf_autopilot::minigames::{is_corpus_solved, rotate_hex_mask_cw, solve_corpus_board, solve_grineer_step};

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

    fn render_synthetic_grineer_frame(
        width: u32,
        height: u32,
        needle_angle: f32,
        pins: &[(f32, bool)],
    ) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [14, 16, 22, 255]);
        // Render sweeping bright needle arc on `r_h in [0.224, 0.262]`.
        let (ns, nc) = needle_angle.sin_cos();
        paint_segment_vh(
            &mut frame,
            0.222 * nc,
            0.222 * ns,
            0.262 * nc,
            0.262 * ns,
            0.008,
            [255, 240, 185, 255],
        );

        // Render toggled pins inward (`r_h in [0.120, 0.146]`) and untoggled pins outward (`[0.170, 0.196]`).
        for &(ang, toggled) in pins {
            let (s, c) = ang.sin_cos();
            let (r0, r1, color) = if toggled {
                (0.118, 0.148, [255, 195, 55, 255])
            } else {
                (0.168, 0.198, [235, 155, 40, 255])
            };
            paint_segment_vh(&mut frame, r0 * c, r0 * s, r1 * c, r1 * s, 0.009, color);
        }
        frame
    }

    fn render_synthetic_corpus_frame(width: u32, height: u32, masks: &[u8; 7]) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [10, 18, 28, 255]);
        let mut tile_vh = [[0.0f32, 0.0f32]; 7];
        for k in 1..=6 {
            let th = -0.5 * PI + ((k - 1) as f32) * (PI / 3.0);
            let (s, c) = th.sin_cos();
            tile_vh[k] = [CORPUS_HEX_PITCH_H * c, CORPUS_HEX_PITCH_H * s];
        }

        for (t, &m) in masks.iter().enumerate() {
            let [cu, cv] = tile_vh[t];
            if m != 0 {
                paint_disc_vh(&mut frame, cu, cv, 0.011, [90, 225, 255, 255]);
            }
            for d in 0..6u8 {
                if ((m >> d) & 1) != 0 {
                    let th = -0.5 * PI + (d as f32) * (PI / 3.0);
                    let (s, c) = th.sin_cos();
                    paint_segment_vh(
                        &mut frame,
                        cu + 0.012 * c,
                        cv + 0.012 * s,
                        cu + 0.082 * c,
                        cv + 0.082 * s,
                        0.0055,
                        [85, 235, 255, 255],
                    );
                }
            }
        }
        frame
    }

    fn render_synthetic_endless_vote_frame(width: u32, height: u32) -> RgbaFrame {
        let mut frame = RgbaFrame::new_full(width, height, [12, 14, 20, 255]);
        // Left Extract button centered at `u_h = -0.33, v_h = +0.02`
        for row in -5..=5 {
            let v = 0.02 + (row as f32) * 0.008;
            paint_segment_vh(&mut frame, -0.44, v, -0.22, v, 0.006, [225, 190, 110, 255]);
        }
        // Right Continue/Battle button centered at `u_h = +0.33, v_h = +0.02`
        for row in -5..=5 {
            let v = 0.02 + (row as f32) * 0.008;
            paint_segment_vh(&mut frame, 0.22, v, 0.44, v, 0.006, [110, 210, 245, 255]);
        }
        frame
    }

    #[test]
    fn poll_modal_vision_is_zero_cost_when_modal_is_none() {
        let before = gdi_capture_count();
        for _ in 0..100 {
            assert_eq!(poll_modal_vision(UiModalState::None, 0, None, 0.02), None);
        }
        assert_eq!(
            gdi_capture_count(),
            before,
            "UiModalState::None must never invoke Win32 GDI capture"
        );
    }

    #[test]
    fn extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9() {
        let pins_truth = [
            (-0.5 * PI, true),
            (0.0, false),
            (0.25 * PI, true),
            (0.75 * PI, false),
            (-0.75 * PI, false),
        ];
        // Needle approaching the untoggled pin at `0.0 rad` (`needle = -0.06`, `omega = +3.0`, `lat = 0.02` -> `0.0`).
        let prev_needle = -0.11f32;
        let cur_needle = -0.06f32;
        let dt_s = 1.0 / 60.0; // omega = +3.0 rad/s

        for &(w, h) in &[(1920u32, 1080u32), (2560, 1440), (3440, 1440)] {
            let full = render_synthetic_grineer_frame(w, h, cur_needle, &pins_truth);
            let roi = modal_roi(UiModalState::ConsoleHack {
                faction: HackFaction::Grineer,
                ciphers_blocked: false,
            })
            .unwrap();
            let cropped = full.crop_norm_roi(roi).expect("crop ROI");

            let obs = extract_grineer_observation(&cropped, Some((prev_needle, dt_s)), 0.02)
                .unwrap_or_else(|| panic!("Grineer extraction failed at {w}x{h}"));

            assert!(
                angular_diff_rad(obs.needle_angle_rad, cur_needle).abs() < 0.025,
                "{w}x{h}: needle err too high: got {}, want {cur_needle}",
                obs.needle_angle_rad
            );
            assert!(
                (obs.angular_vel_rad_s - 3.0).abs() < 0.35,
                "{w}x{h}: omega got {}",
                obs.angular_vel_rad_s
            );
            assert_eq!(obs.pins.len(), pins_truth.len(), "{w}x{h}: pin count mismatch");

            for &(want_ang, want_toggled) in &pins_truth {
                let matched = obs
                    .pins
                    .iter()
                    .min_by(|a, b| {
                        angular_diff_rad(a.angle_rad, want_ang)
                            .abs()
                            .partial_cmp(&angular_diff_rad(b.angle_rad, want_ang).abs())
                            .unwrap()
                    })
                    .unwrap();
                assert!(
                    angular_diff_rad(matched.angle_rad, want_ang).abs() < 0.03,
                    "{w}x{h}: pin angle mismatch"
                );
                assert_eq!(matched.toggled, want_toggled, "{w}x{h}: toggled state mismatch");
            }

            let step = solve_grineer_step(&obs);
            assert!(
                step.press_space,
                "{w}x{h}: extracted Grineer frame should trigger Space lead pulse"
            );
        }
    }

    #[test]
    fn extract_corpus_hex_masks_and_solve_across_16x9_and_21x9() {
        // Complex 4-way center hub + outer ring chord, scrambled with arbitrary rotations!
        let mut solved = [0u8; 7];
        // Center `0` connected to `1` (d=0), `2` (d=1), `4` (d=3), `6` (d=5), plus ring `1-2` and `6-1`.
        solved[0] = (1 << 0) | (1 << 1) | (1 << 3) | (1 << 5);
        solved[1] = (1 << 3) | (1 << 2) | (1 << 4);
        solved[2] = (1 << 4) | (1 << 5);
        solved[4] = 1 << 0;
        solved[6] = (1 << 2) | (1 << 1);
        assert!(is_corpus_solved(&solved));

        let rots = [2u8, 5, 4, 0, 5, 0, 3];
        let mut scrambled = [0u8; 7];
        for i in 0..7 {
            scrambled[i] = rotate_hex_mask_cw(solved[i], rots[i]);
        }

        for &(w, h) in &[(1920u32, 1080u32), (2560, 1440), (3440, 1440), (2560, 1080)] {
            let full = render_synthetic_corpus_frame(w, h, &scrambled);
            let roi = modal_roi(UiModalState::ConsoleHack {
                faction: HackFaction::Corpus,
                ciphers_blocked: false,
            })
            .unwrap();
            let cropped = full.crop_norm_roi(roi).expect("crop Corpus ROI");

            let ext = extract_corpus_hex_masks(&cropped)
                .unwrap_or_else(|| panic!("Corpus extraction failed at {w}x{h}"));
            assert_eq!(ext.masks, scrambled, "{w}x{h}: extracted hex masks mismatch");

            let sol = solve_corpus_board(&ext.masks, &ext.centers)
                .unwrap_or_else(|| panic!("Corpus solver failed on extracted masks at {w}x{h}"));
            assert!(is_corpus_solved(&sol.solved_masks));
        }
    }

    #[test]
    fn detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames() {
        for &(w, h) in &[(1920u32, 1080u32), (2560, 1440), (3440, 1440)] {
            let full = render_synthetic_endless_vote_frame(w, h);
            let roi = modal_roi(UiModalState::EndlessVote {
                completed_rotations: 1,
            })
            .unwrap();
            let cropped = full.crop_norm_roi(roi).expect("crop vote ROI");

            let btns = detect_endless_vote_buttons(&cropped)
                .unwrap_or_else(|| panic!("EndlessVote detection failed at {w}x{h}"));

            let want_left = full.centered_vh_to_client_norm(-0.33, 0.02);
            let want_right = full.centered_vh_to_client_norm(0.33, 0.02);
            assert!(
                (btns.extract_norm[0] - want_left[0]).abs() < 0.02
                    && (btns.extract_norm[1] - want_left[1]).abs() < 0.02,
                "{w}x{h}: extract button norm mismatch: got {:?}, want {:?}",
                btns.extract_norm,
                want_left
            );
            assert!(
                (btns.continue_norm[0] - want_right[0]).abs() < 0.02
                    && (btns.continue_norm[1] - want_right[1]).abs() < 0.02,
                "{w}x{h}: continue button norm mismatch: got {:?}, want {:?}",
                btns.continue_norm,
                want_right
            );
        }

        // Uniform dark and uniform bright screens must both return `None` (zero false positives).
        let dark = RgbaFrame::new_full(1920, 1080, [10, 10, 12, 255]);
        let bright = RgbaFrame::new_full(1920, 1080, [245, 245, 245, 255]);
        assert_eq!(detect_endless_vote_buttons(&dark), None);
        assert_eq!(detect_endless_vote_buttons(&bright), None);
        assert_eq!(extract_corpus_hex_masks(&dark), None);
        assert_eq!(extract_corpus_hex_masks(&bright), None);
        assert_eq!(extract_grineer_observation(&dark, None, 0.02), None);
        assert_eq!(extract_grineer_observation(&bright, None, 0.02), None);
    }

    #[test]
    fn ui_vision_find_label_and_resolve_planet_work_for_any_mission() {
        let mk = |text: &str, cx: f32, cy: f32| OcrTextBox {
            text: text.to_owned(),
            min_x: cx - 0.03,
            min_y: cy - 0.015,
            max_x: cx + 0.03,
            max_y: cy + 0.015,
            center: [cx, cy],
            score: 1.0,
        };
        let boxes = vec![
            mk("ЗВЁЗДНАЯ КАРТА", 0.21, 0.32),
            mk("• HEPIT", 0.499, 0.376),
            mk("UKKO", 0.384, 0.711),
            mk("УМЕНЬШИТЬ МАСШТАБ", 0.872, 0.933),
            mk("ОБЕЗДН", 0.292, 0.181),
        ];

        assert_eq!(find_ui_label(&boxes, &["ukko"]).unwrap().center, [0.384, 0.711]);
        assert_eq!(find_ui_label(&boxes, &["HEPIT"]).unwrap().center, [0.499, 0.376]);
        assert_eq!(
            find_ui_label(&boxes, &["звездная карта", "navigation"]).unwrap().center,
            [0.21, 0.32]
        );
        assert_eq!(
            find_ui_label(&boxes, &["уменьшить масштаб", "zoom out"]).unwrap().center,
            [0.872, 0.933]
        );
        assert_eq!(find_ui_label(&boxes, &["hydron"]), None);

        let (void_aliases, node) = resolve_mission_planet("ukko");
        assert_eq!(node, "ukko");
        assert!(void_aliases.unwrap().iter().any(|s| s == "БЕЗДНА"));

        let (sedna_aliases, node2) = resolve_mission_planet("sedna/hydron");
        assert_eq!(node2, "hydron");
        assert!(sedna_aliases.unwrap().iter().any(|s| s == "СЕДНА"));

        let (custom_aliases, node3) = resolve_mission_planet("земля/mantle");
        assert_eq!(node3, "mantle");
        assert!(custom_aliases.unwrap().iter().any(|s| s == "ЗЕМЛЯ"));
    }

    fn test_ocr_box(text: &str, cx: f32, cy: f32) -> OcrTextBox {
        OcrTextBox {
            text: text.to_owned(),
            min_x: cx - 0.03,
            min_y: cy - 0.015,
            max_x: cx + 0.03,
            max_y: cy + 0.015,
            center: [cx, cy],
            score: 1.0,
        }
    }

    #[test]
    fn ui_vision_find_label_folds_cyrillic_latin_homoglyphs() {
        let cases = [
            ("MAPC", "МАРС"),
            ("CATYPH", "САТУРН"),
            ("HEПTYH", "НЕПТУН"),
            ("мOT", "MOT"),
            ("ЛYA", "ЛУА"),
            ("YPAH", "УРАН"),
            ("МЕPКУPИЙ", "МЕРКУРИЙ"),
            ("BЕНЕРА", "ВЕНЕРА"),
        ];
        for (ocr_text, alias) in cases {
            let boxes = vec![
                test_ocr_box("НЕИЗВЕСТНО", 0.1, 0.1),
                test_ocr_box(ocr_text, 0.5, 0.5),
            ];
            let matched = find_ui_label(&boxes, &[alias]);
            assert_eq!(
                matched.as_ref().map(|b| b.text.as_str()),
                Some(ocr_text),
                "expected `{ocr_text}` to match `{alias}`"
            );
        }

        // Homoglyph-folded exact match must outrank a 1-edit fuzzy distractor (tier 0 vs tier 2).
        let boxes = vec![
            test_ocr_box("МАРШ", 0.2, 0.2),
            test_ocr_box("MAPC", 0.6, 0.6),
        ];
        assert_eq!(find_ui_label(&boxes, &["МАРС"]).unwrap().center, [0.6, 0.6]);
    }

    #[test]
    fn ui_vision_find_label_folds_digit_three_only_in_alphabetic_tokens() {
        for (ocr_text, alias) in [
            ("BЕ3ДНА", "БЕЗДНА"),
            ("БЕ3ДНА", "БЕЗДНА"),
            ("МАГА3ИH", "МАГАЗИН"),
        ] {
            let boxes = vec![
                test_ocr_box("ЗЕМЛЯ", 0.1, 0.1),
                test_ocr_box(ocr_text, 0.5, 0.5),
            ];
            let matched = find_ui_label(&boxes, &[alias]);
            assert_eq!(
                matched.as_ref().map(|b| b.text.as_str()),
                Some(ocr_text),
                "expected `{ocr_text}` to match `{alias}`"
            );
        }

        // `БЕ3ДНА` folds to exact `БЕЗДНА` (tier 0), beating a 1-edit distractor.
        let boxes = vec![
            test_ocr_box("БЕЗДН", 0.2, 0.2),
            test_ocr_box("БЕ3ДНА", 0.7, 0.7),
        ];
        assert_eq!(find_ui_label(&boxes, &["БЕЗДНА"]).unwrap().center, [0.7, 0.7]);

        // Pure numeric tokens `"30"` and `"3"` must not fold `'3'` into `'з'`.
        let numeric_boxes = vec![
            test_ocr_box("30", 0.2, 0.2),
            test_ocr_box("3", 0.4, 0.4),
            test_ocr_box("УРОВЕНЬ 30", 0.6, 0.6),
        ];
        assert_eq!(find_ui_label(&numeric_boxes, &["30"]).unwrap().center, [0.2, 0.2]);
        assert_eq!(find_ui_label(&numeric_boxes, &["3"]).unwrap().center, [0.4, 0.4]);
        assert_eq!(find_ui_label(&numeric_boxes, &["уровень 30"]).unwrap().center, [0.6, 0.6]);
        assert_eq!(find_ui_label(&numeric_boxes, &["з0"]), None);
        assert_eq!(find_ui_label(&numeric_boxes, &["зо"]), None);
        assert_eq!(find_ui_label(&numeric_boxes, &["з"]), None);
        assert_eq!(
            find_ui_label(&[test_ocr_box("УРОВЕНЬ 30", 0.6, 0.6)], &["30"])
                .unwrap()
                .center,
            [0.6, 0.6]
        );
        assert_eq!(
            find_ui_label(&[test_ocr_box("УРОВЕНЬ 30", 0.6, 0.6)], &["з0"]),
            None
        );

        // Unrelated labels must return `None`.
        let unrelated = vec![
            test_ocr_box("ЗЕМЛЯ", 0.1, 0.1),
            test_ocr_box("30", 0.2, 0.2),
            test_ocr_box("3", 0.3, 0.3),
            test_ocr_box("MAPC", 0.4, 0.4),
        ];
        assert_eq!(find_ui_label(&unrelated, &["БЕЗДНА"]), None);
        assert_eq!(find_ui_label(&unrelated, &["МАГАЗИН"]), None);
    }

    #[test]
    fn ui_vision_find_label_matches_space_collapsed_multi_word_aliases() {
        // Space-collapsed exact match (tier 0) must beat a substring match (tier 1).
        let zoom_boxes = vec![
            test_ocr_box("[ПКМ] УМЕНЬШИТЬ МАСШТАБ", 0.2, 0.2),
            test_ocr_box("УМЕНЬШИТЬМАСШТАБ", 0.872, 0.933),
        ];
        assert_eq!(
            find_ui_label(&zoom_boxes, &["УМЕНЬШИТЬ МАСШТАБ"]).unwrap().center,
            [0.872, 0.933]
        );

        let phobos_boxes = vec![
            test_ocr_box("УЗЕЛ К ФОБОСУ", 0.2, 0.2),
            test_ocr_box("КФОБОСУ", 0.61, 0.44),
        ];
        assert_eq!(
            find_ui_label(&phobos_boxes, &["к фобосу"]).unwrap().center,
            [0.61, 0.44]
        );

        // Merged multi-word token embedded inside a longer label matches at tier 1 (substring).
        let embedded = vec![
            test_ocr_box("[ПКМ] УМЕНЬШИТЬМАСШТАБ", 0.85, 0.92),
            test_ocr_box("УЗЕЛ КФОБОСУ", 0.42, 0.31),
        ];
        assert_eq!(
            find_ui_label(&embedded, &["уменьшить масштаб"]).unwrap().center,
            [0.85, 0.92]
        );
        assert_eq!(
            find_ui_label(&embedded, &["к фобосу"]).unwrap().center,
            [0.42, 0.31]
        );

        // Single-word aliases must not match across word boundaries via space collapsing.
        let boundary = vec![test_ocr_box("STAR ESCAPE", 0.5, 0.5)];
        assert_eq!(find_ui_label(&boundary, &["ares"]), None);
        assert_eq!(find_ui_label(&embedded, &["к юпитеру"]), None);
    }

    #[test]
    fn detect_incarnon_full_charge_distinguishes_full_active_partial_red_glow_and_flash() {
        let white = [245, 245, 245, 255];
        let cyan = [62, 185, 160, 255];
        let dark_bg = [40, 48, 48, 255];

        // 1) Partial charge (left white arc only, no cyan chevron) -> NotReady
        let mut partial = RgbaFrame::new_full(1920, 1080, dark_bg);
        paint_segment_vh(&mut partial, -0.033, 0.028, -0.010, 0.034, 0.0022, white);
        let partial_roi = partial.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
        assert_eq!(classify_incarnon_reticle(&partial_roi), IncarnonReticleState::NotReady);
        assert!(!detect_incarnon_full_charge(&partial_roi));

        // 2) Full charge (white bar + cyan ready chevron below) -> Ready on 1080p & 1440p
        for (w, h) in [(1920, 1080), (2560, 1440)] {
            let mut full = RgbaFrame::new_full(w, h, dark_bg);
            paint_segment_vh(&mut full, -0.034, 0.028, 0.034, 0.034, 0.0022, white);
            paint_segment_vh(&mut full, -0.008, 0.041, 0.008, 0.041, 0.0026, cyan);
            let roi = full.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
            assert_eq!(
                classify_incarnon_reticle(&roi),
                IncarnonReticleState::Ready,
                "expected Ready at {w}x{h}"
            );
            assert!(detect_incarnon_full_charge(&roi));
        }

        // 3) Active Incarnon form (cyan bar + cyan chevron, even over bright white background) -> Active
        let mut active = RgbaFrame::new_full(1920, 1080, dark_bg);
        paint_segment_vh(&mut active, -0.035, 0.026, 0.035, 0.026, 0.005, white);
        paint_segment_vh(&mut active, -0.034, 0.030, 0.034, 0.035, 0.0025, cyan);
        paint_segment_vh(&mut active, -0.009, 0.042, 0.009, 0.042, 0.0026, cyan);
        let active_roi = active.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
        assert_eq!(classify_incarnon_reticle(&active_roi), IncarnonReticleState::Active);
        assert!(!detect_incarnon_full_charge(&active_roi));

        // 4) Drained Active Incarnon (only left cyan wing remaining over bright white bg) -> Active
        let mut drained = RgbaFrame::new_full(1920, 1080, dark_bg);
        paint_segment_vh(&mut drained, -0.034, 0.032, 0.034, 0.032, 0.004, white);
        paint_segment_vh(&mut drained, -0.034, 0.028, -0.016, 0.034, 0.0025, cyan);
        paint_segment_vh(&mut drained, -0.008, 0.042, 0.008, 0.042, 0.0026, cyan);
        let drained_roi = drained.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
        assert_eq!(classify_incarnon_reticle(&drained_roi), IncarnonReticleState::Active);

        // 5) Full white arc with bright red enemy highlight underneath (no cyan) -> NotReady
        let mut red_bg = RgbaFrame::new_full(1920, 1080, dark_bg);
        paint_segment_vh(&mut red_bg, -0.034, 0.028, 0.034, 0.034, 0.0022, white);
        paint_segment_vh(&mut red_bg, -0.014, 0.042, 0.014, 0.042, 0.004, [245, 30, 30, 255]);
        let red_roi = red_bg.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
        assert_eq!(classify_incarnon_reticle(&red_roi), IncarnonReticleState::NotReady);

        // 6) Bright cyan flashbang flooding the whole ROI -> rejected by outer background guard
        let flash = RgbaFrame::new_full(1920, 1080, cyan);
        let flash_roi = flash.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
        assert_eq!(classify_incarnon_reticle(&flash_roi), IncarnonReticleState::NotReady);

        // 7) Full white bar with small stray cyan energy spark in background -> still Ready
        let mut spark = RgbaFrame::new_full(1920, 1080, dark_bg);
        paint_segment_vh(&mut spark, -0.034, 0.028, 0.034, 0.034, 0.0022, white);
        paint_segment_vh(&mut spark, -0.008, 0.041, 0.008, 0.041, 0.0026, cyan);
        // 3x4 stray cyan spark in upper bar gap (12 px) must neither block Ready nor fake Active.
        for y in 565..569 {
            for x in 960..963 {
                spark.set_px(x, y, cyan);
            }
        }
        let spark_roi = spark.crop_norm_roi(INCARNON_RETICLE_ROI).unwrap();
        assert_eq!(classify_incarnon_reticle(&spark_roi), IncarnonReticleState::Ready);
    }
}

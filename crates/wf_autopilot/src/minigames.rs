//! Deterministic console hacking solvers (`Grineer`, `Corpus` 7-hex DFS, `Narmer`) and
//! `HackController` policy (`AutoCipherWithFallback`, `CipherOnly`, `ManualSolverOnly`) (#66).
//!
//! Pure Rust with zero Win32 dependencies; all live client-rect capture lives in `ui_vision.rs`.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};
use wf_proto::{CursorMode, HackFaction, HackMode, KeybindsConfig, UiModalState};

/// Maximum wait time (`s`) after emitting `[Y]` cipher before falling back to `MinigameSolver`.
pub const CIPHER_FALLBACK_TIMEOUT_S: f32 = 0.45;

/// Angular hit window (`rad`) around an untoggled Grineer pin at predicted impact time.
pub const GRINEER_HIT_TOLERANCE_RAD: f32 = 0.11;

/// Safety guard (`rad`) around already-toggled Grineer pins so `Space` never un-pops a locked pin.
const GRINEER_TOGGLED_GUARD_RAD: f32 = 0.16;

/// Default normalized height-relative center-to-center pitch of Warframe's 7-hex Corpus grid.
pub const CORPUS_HEX_PITCH_H: f32 = 0.175;

/// Maps common keybind names (`"Y"`, `"Space"`, `"Esc"`, `"F1".."F12"`, `"A".."Z"`, `"0".."9"`)
/// to hardware AT Set 1 scan codes used by Warframe's raw input layer.
pub fn scancode_for_key_name(name: &str) -> Option<u16> {
    match name.trim().to_ascii_uppercase().as_str() {
        "ESC" | "ESCAPE" => Some(0x01),
        "1" => Some(0x02),
        "2" => Some(0x03),
        "3" => Some(0x04),
        "4" => Some(0x05),
        "5" => Some(0x06),
        "6" => Some(0x07),
        "7" => Some(0x08),
        "8" => Some(0x09),
        "9" => Some(0x0A),
        "0" => Some(0x0B),
        "TAB" => Some(0x0F),
        "Q" => Some(0x10),
        "W" => Some(0x11),
        "E" => Some(0x12),
        "R" => Some(0x13),
        "T" => Some(0x14),
        "Y" => Some(0x15),
        "U" => Some(0x16),
        "I" => Some(0x17),
        "O" => Some(0x18),
        "P" => Some(0x19),
        "ENTER" | "RETURN" => Some(0x1C),
        "A" => Some(0x1E),
        "S" => Some(0x1F),
        "D" => Some(0x20),
        "F" => Some(0x21),
        "G" => Some(0x22),
        "H" => Some(0x23),
        "J" => Some(0x24),
        "K" => Some(0x25),
        "L" => Some(0x26),
        "Z" => Some(0x2C),
        "X" => Some(0x2D),
        "C" => Some(0x2E),
        "V" => Some(0x2F),
        "B" => Some(0x30),
        "N" => Some(0x31),
        "M" => Some(0x32),
        "SPACE" => Some(0x39),
        "F1" => Some(0x3B),
        "F2" => Some(0x3C),
        "F3" => Some(0x3D),
        "F4" => Some(0x3E),
        "F5" => Some(0x3F),
        "F6" => Some(0x40),
        "F7" => Some(0x41),
        "F8" => Some(0x42),
        "F9" => Some(0x43),
        "F10" => Some(0x44),
        "F11" => Some(0x57),
        "F12" => Some(0x58),
        _ => None,
    }
}

/// Signed shortest angular difference `a - b` wrapped into `[-PI, PI)`.
#[inline]
pub fn angular_diff_rad(a: f32, b: f32) -> f32 {
    (a - b + PI).rem_euclid(TAU) - PI
}

// ── Grineer / Orokin Rotor Timing Solver ─────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrineerPin {
    pub angle_rad: f32,
    pub toggled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GrineerObservation {
    pub needle_angle_rad: f32,
    pub angular_vel_rad_s: f32,
    pub pins: Vec<GrineerPin>,
    pub latency_comp_s: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrineerStep {
    pub press_space: bool,
    pub target_pin_idx: Option<usize>,
    pub predicted_angle_rad: f32,
}

/// Predicts lead rotor angle `needle + omega * latency_comp_s` and pulses `Space` strictly when
/// crossing an untoggled pin within `<= 0.11 rad` while staying clear of all toggled pins.
pub fn solve_grineer_step(obs: &GrineerObservation) -> GrineerStep {
    if !obs.needle_angle_rad.is_finite()
        || !obs.angular_vel_rad_s.is_finite()
        || !obs.latency_comp_s.is_finite()
    {
        return GrineerStep {
            press_space: false,
            target_pin_idx: None,
            predicted_angle_rad: 0.0,
        };
    }

    let predicted = obs.needle_angle_rad + obs.angular_vel_rad_s * obs.latency_comp_s.max(0.0);

    let mut min_toggled_err = f32::INFINITY;
    let mut best_untoggled: Option<(usize, f32)> = None;

    for (idx, pin) in obs.pins.iter().enumerate() {
        if !pin.angle_rad.is_finite() {
            continue;
        }
        let err = angular_diff_rad(predicted, pin.angle_rad).abs();
        if pin.toggled {
            if err < min_toggled_err {
                min_toggled_err = err;
            }
        } else if best_untoggled.is_none_or(|(_, best)| err < best) {
            best_untoggled = Some((idx, err));
        }
    }

    if min_toggled_err <= GRINEER_TOGGLED_GUARD_RAD {
        return GrineerStep {
            press_space: false,
            target_pin_idx: None,
            predicted_angle_rad: predicted,
        };
    }

    if let Some((idx, err)) = best_untoggled {
        if err <= GRINEER_HIT_TOLERANCE_RAD && err < min_toggled_err {
            return GrineerStep {
                press_space: true,
                target_pin_idx: Some(idx),
                predicted_angle_rad: predicted,
            };
        }
    }

    GrineerStep {
        press_space: false,
        target_pin_idx: None,
        predicted_angle_rad: predicted,
    }
}

// ── Corpus 7-Hexagon Graph Solver ────────────────────────────────────────────────────────────────

/// Shared undirected internal borders `(tile_a, dir_a, tile_b, dir_b)` on the 7-hex Corpus grid.
/// `0` = center hex; `1..=6` = outer ring clockwise starting at Top (`-90 deg`).
pub const CORPUS_INTERNAL_EDGES: [(usize, u8, usize, u8); 12] = [
    (0, 0, 1, 3),
    (0, 1, 2, 4),
    (0, 2, 3, 5),
    (0, 3, 4, 0),
    (0, 4, 5, 1),
    (0, 5, 6, 2),
    (1, 2, 2, 5),
    (2, 3, 3, 0),
    (3, 4, 4, 1),
    (4, 5, 5, 2),
    (5, 0, 6, 3),
    (6, 1, 1, 4),
];

/// Rotates a 6-bit Corpus hexagon edge mask (`bits 0..6`) clockwise by `steps_cw * 60 deg`.
#[inline]
pub const fn rotate_hex_mask_cw(mask: u8, steps_cw: u8) -> u8 {
    let m = mask & 0x3F;
    let s = steps_cw % 6;
    if s == 0 {
        m
    } else {
        ((m << s) | (m >> (6 - s))) & 0x3F
    }
}

/// Out-of-bounds 6-bit edge mask for outer tile `tile_idx` (`1..=6`). `0` for center tile `0`.
#[inline]
pub const fn corpus_oob_mask(tile_idx: usize) -> u8 {
    if tile_idx == 0 || tile_idx > 6 {
        return 0;
    }
    let d = (tile_idx - 1) as u8;
    (1 << d) | (1 << ((d + 1) % 6)) | (1 << ((d + 5) % 6))
}

/// Default client-normalized `[norm_x, norm_y]` centers for the 7-hex Corpus grid given
/// client `aspect_w_over_h` (`width / height`, e.g. `16.0/9.0` or `21.0/9.0`).
pub fn default_corpus_hex_centers(aspect_w_over_h: f32) -> [[f32; 2]; 7] {
    let inv_aspect = if aspect_w_over_h.is_finite() && aspect_w_over_h > 0.1 {
        1.0 / aspect_w_over_h
    } else {
        9.0 / 16.0
    };
    let mut out = [[0.5f32, 0.5f32]; 7];
    for k in 1..=6 {
        let theta = -0.5 * PI + ((k - 1) as f32) * (PI / 3.0);
        let (sin_t, cos_t) = theta.sin_cos();
        out[k] = [
            0.5 + CORPUS_HEX_PITCH_H * cos_t * inv_aspect,
            0.5 + CORPUS_HEX_PITCH_H * sin_t,
        ];
    }
    out
}

/// Returns `true` iff every tile has zero out-of-bounds edges and every internal border matches reciprocally.
pub fn is_corpus_solved(masks: &[u8; 7]) -> bool {
    for (idx, &raw) in masks.iter().enumerate() {
        if ((raw & 0x3F) & corpus_oob_mask(idx)) != 0 {
            return false;
        }
    }
    for &(ta, da, tb, db) in &CORPUS_INTERNAL_EDGES {
        let ea = (masks[ta] >> da) & 1;
        let eb = (masks[tb] >> db) & 1;
        if ea != eb {
            return false;
        }
    }
    true
}

fn is_corpus_single_component(masks: &[u8; 7]) -> bool {
    let mut active_tiles = 0u8;
    for (i, &m) in masks.iter().enumerate() {
        if (m & 0x3F) != 0 {
            active_tiles |= 1 << i;
        }
    }
    if active_tiles == 0 {
        return true;
    }
    let mut visited = 1u8 << active_tiles.trailing_zeros();
    for _ in 0..7 {
        let prev = visited;
        for &(ta, da, tb, db) in &CORPUS_INTERNAL_EDGES {
            if ((masks[ta] >> da) & 1) != 0 && ((masks[tb] >> db) & 1) != 0 {
                if (visited & (1 << ta)) != 0 {
                    visited |= 1 << tb;
                }
                if (visited & (1 << tb)) != 0 {
                    visited |= 1 << ta;
                }
            }
        }
        if visited == prev {
            break;
        }
    }
    visited == active_tiles
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CorpusClick {
    pub tile_idx: usize,
    /// `true` = Left-Click (`+60 deg` CW), `false` = Right-Click (`-60 deg` CCW).
    pub clockwise: bool,
    pub norm_x: f32,
    pub norm_y: f32,
}

impl CorpusClick {
    #[inline]
    pub fn to_cursor_mode(&self) -> CursorMode {
        CursorMode::AbsoluteUiCursor {
            norm_x: self.norm_x,
            norm_y: self.norm_y,
            click_left: self.clockwise,
            click_right: !self.clockwise,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CorpusSolution {
    pub steps_cw: [u8; 7],
    pub solved_masks: [u8; 7],
    pub clicks: Vec<CorpusClick>,
    pub visited_nodes: u32,
}

#[derive(Clone, Copy)]
struct HexCandidate {
    mask: u8,
    steps_cw: u8,
    cost: u8,
}

/// Exact neighbor-pruned DFS solver over the 7-tile Corpus hexagonal grid.
/// Prefers single-component connected circuits and minimizes total mouse clicks using CCW right-clicks
/// whenever `4` or `5` CW steps would be required.
pub fn solve_corpus_board(masks: &[u8; 7], centers: &[[f32; 2]; 7]) -> Option<CorpusSolution> {
    const STEP_ORDER: [(u8, u8); 6] = [(0, 0), (1, 1), (5, 1), (2, 2), (4, 2), (3, 3)];

    let mut cands = [[HexCandidate { mask: 0, steps_cw: 0, cost: 0 }; 6]; 7];
    let mut cand_len = [0usize; 7];

    for t in 0..7 {
        let oob = corpus_oob_mask(t);
        let mut seen_masks = 0u64;
        for &(steps_cw, cost) in &STEP_ORDER {
            let m = rotate_hex_mask_cw(masks[t], steps_cw);
            if (m & oob) != 0 {
                continue;
            }
            let bit = 1u64 << m;
            if (seen_masks & bit) != 0 {
                continue;
            }
            seen_masks |= bit;
            cands[t][cand_len[t]] = HexCandidate { mask: m, steps_cw, cost };
            cand_len[t] += 1;
        }
        if cand_len[t] == 0 {
            return None;
        }
    }

    let mut visited_nodes = 0u32;
    let mut cur_masks = [0u8; 7];
    let mut cur_steps = [0u8; 7];
    // `(disconnected_penalty, total_clicks, steps_cw, solved_masks)`
    let mut best: Option<(u8, u8, [u8; 7], [u8; 7])> = None;

    fn dfs(
        depth: usize,
        cands: &[[HexCandidate; 6]; 7],
        cand_len: &[usize; 7],
        cur_masks: &mut [u8; 7],
        cur_steps: &mut [u8; 7],
        cur_cost: u8,
        visited_nodes: &mut u32,
        best: &mut Option<(u8, u8, [u8; 7], [u8; 7])>,
    ) {
        if let Some((best_disc, best_cost, _, _)) = *best {
            if best_disc == 0 && cur_cost >= best_cost {
                return;
            }
        }
        if depth == 7 {
            let disc = u8::from(!is_corpus_single_component(cur_masks));
            if best.is_none_or(|(bd, bc, _, _)| (disc, cur_cost) < (bd, bc)) {
                *best = Some((disc, cur_cost, *cur_steps, *cur_masks));
            }
            return;
        }

        for i in 0..cand_len[depth] {
            *visited_nodes += 1;
            let c = cands[depth][i];
            if depth >= 1 {
                let d = (depth - 1) as u8;
                // Must match center tile `0` along radial edge `d`.
                if ((c.mask >> ((d + 3) % 6)) & 1) != ((cur_masks[0] >> d) & 1) {
                    continue;
                }
                // Must match previous ring neighbor `depth - 1` along CCW border.
                if depth >= 2 {
                    let prev_cw_dir = d % 6; // `((d - 1) + 2) % 6 == (d + 1) % 6`
                    let prev_dir = (d + 1) % 6;
                    let my_ccw_dir = (d + 4) % 6;
                    let _ = prev_cw_dir;
                    if ((c.mask >> my_ccw_dir) & 1) != ((cur_masks[depth - 1] >> prev_dir) & 1) {
                        continue;
                    }
                }
                // Tile `6` closes the outer ring against tile `1`.
                if depth == 6 && (((c.mask >> 1) & 1) != ((cur_masks[1] >> 4) & 1)) {
                    continue;
                }
            }

            cur_masks[depth] = c.mask;
            cur_steps[depth] = c.steps_cw;
            dfs(
                depth + 1,
                cands,
                cand_len,
                cur_masks,
                cur_steps,
                cur_cost + c.cost,
                visited_nodes,
                best,
            );
        }
    }

    dfs(
        0,
        &cands,
        &cand_len,
        &mut cur_masks,
        &mut cur_steps,
        0,
        &mut visited_nodes,
        &mut best,
    );

    let (_, _, steps_cw, solved_masks) = best?;
    let mut clicks = Vec::with_capacity(14);
    for (tile_idx, &s) in steps_cw.iter().enumerate() {
        let [norm_x, norm_y] = centers[tile_idx];
        match s % 6 {
            0 => {}
            n @ 1..=3 => {
                for _ in 0..n {
                    clicks.push(CorpusClick {
                        tile_idx,
                        clockwise: true,
                        norm_x,
                        norm_y,
                    });
                }
            }
            n @ 4..=5 => {
                for _ in 0..(6 - n) {
                    clicks.push(CorpusClick {
                        tile_idx,
                        clockwise: false,
                        norm_x,
                        norm_y,
                    });
                }
            }
            _ => unreachable!(),
        }
    }

    Some(CorpusSolution {
        steps_cw,
        solved_masks,
        clicks,
        visited_nodes,
    })
}

/// Emits the next single `AbsoluteUiCursor` click to advance a Corpus board toward solved state,
/// or `None` if already solved or unsolvable.
pub fn solve_corpus_step(masks: &[u8; 7], centers: &[[f32; 2]; 7]) -> Option<CursorMode> {
    if is_corpus_solved(masks) && is_corpus_single_component(masks) {
        return None;
    }
    let sol = solve_corpus_board(masks, centers)?;
    sol.clicks.first().map(CorpusClick::to_cursor_mode)
}

// ── Narmer Mirror Solver ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NarmerNode {
    pub norm_x: f32,
    pub norm_y: f32,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NarmerObservation {
    pub cursor_norm: Option<[f32; 2]>,
    pub mirrored: bool,
    pub nodes: Vec<NarmerNode>,
    pub align_tol: f32,
}

/// Transforms a desired puzzle-space target `(norm_x, norm_y)` into real UI cursor coordinates
/// during Narmer's mirrored connect phase (`norm' = 1.0 - norm`).
#[inline]
pub fn narmer_mirror_coords(norm_x: f32, norm_y: f32) -> [f32; 2] {
    [(1.0 - norm_x).clamp(0.0, 1.0), (1.0 - norm_y).clamp(0.0, 1.0)]
}

/// Computes the `AbsoluteUiCursor` target for the next unconnected Narmer node, reflecting across
/// `(0.5, 0.5)` during the mirrored phase and clicking left once aligned within `align_tol`.
pub fn solve_narmer_step(obs: &NarmerObservation) -> Option<CursorMode> {
    let target = obs.nodes.iter().find(|n| !n.connected)?;
    if !target.norm_x.is_finite() || !target.norm_y.is_finite() {
        return None;
    }

    let [norm_x, norm_y] = if obs.mirrored {
        narmer_mirror_coords(target.norm_x, target.norm_y)
    } else {
        [target.norm_x.clamp(0.0, 1.0), target.norm_y.clamp(0.0, 1.0)]
    };

    let aligned = match obs.cursor_norm {
        Some([cx, cy]) if cx.is_finite() && cy.is_finite() => {
            (cx - norm_x).hypot(cy - norm_y) <= obs.align_tol.max(1e-4)
        }
        _ => true,
    };

    Some(CursorMode::AbsoluteUiCursor {
        norm_x,
        norm_y,
        click_left: aligned,
        click_right: false,
    })
}

// ── HackController Policy & Modal State Machine ──────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq)]
pub enum MinigameObservation {
    #[default]
    None,
    Grineer(GrineerObservation),
    Corpus {
        masks: [u8; 7],
        centers: [[f32; 2]; 7],
    },
    Narmer(NarmerObservation),
}

#[derive(Clone, Debug, PartialEq)]
pub struct HackOutput {
    pub active: bool,
    pub key_tap: Option<String>,
    pub scan_code: Option<u16>,
    pub cursor_mode: CursorMode,
    /// True on the tick a `ConsoleHack` closes back to gameplay so callers immediately clear
    /// `InteractiveBarrier` wait state alongside restoring `Relative3DCamera`.
    pub clear_barrier_wait: bool,
    pub using_manual_solver: bool,
}

impl HackOutput {
    fn inactive(clear_barrier_wait: bool) -> Self {
        Self {
            active: false,
            key_tap: None,
            scan_code: None,
            cursor_mode: CursorMode::Relative3DCamera,
            clear_barrier_wait,
            using_manual_solver: false,
        }
    }

    fn key(key_name: &str, using_manual_solver: bool) -> Self {
        Self {
            active: true,
            key_tap: Some(key_name.to_owned()),
            scan_code: scancode_for_key_name(key_name),
            cursor_mode: CursorMode::Relative3DCamera,
            clear_barrier_wait: false,
            using_manual_solver,
        }
    }
}

/// Stateful policy controller mediating `HackMode` (`AutoCipherWithFallback`, `CipherOnly`,
/// `ManualSolverOnly`) and dispatching to the deterministic puzzle solvers.
#[derive(Clone, Debug, Default)]
pub struct HackController {
    in_console_hack: bool,
    elapsed_in_hack_s: f32,
    cipher_sent: bool,
    cancel_sent: bool,
    fallback_latched: bool,
    grineer_cooldown_s: f32,
    last_grineer_toggled_mask: u16,
    corpus_click_cooldown_s: f32,
    last_corpus_masks: [u8; 7],
    last_cursor_hover: Option<[f32; 2]>,
    narmer_click_cooldown_s: f32,
    last_narmer_connected_mask: u16,
}

impl HackController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn step(
        &mut self,
        modal: UiModalState,
        mode: HackMode,
        keybinds: &KeybindsConfig,
        dt_s: f32,
        obs: &MinigameObservation,
    ) -> HackOutput {
        let dt = if dt_s.is_finite() && dt_s > 0.0 { dt_s } else { 0.0 };

        let UiModalState::ConsoleHack {
            faction,
            ciphers_blocked,
        } = modal
        else {
            let just_exited = self.in_console_hack;
            if just_exited {
                self.reset();
            }
            return HackOutput::inactive(just_exited);
        };

        self.in_console_hack = true;
        // Narmer consoles never allow ciphers regardless of mission modifiers.
        let effectively_blocked = ciphers_blocked || faction == HackFaction::Narmer;

        match mode {
            HackMode::CipherOnly => {
                if effectively_blocked || self.elapsed_in_hack_s > CIPHER_FALLBACK_TIMEOUT_S {
                    if !self.cancel_sent {
                        self.cancel_sent = true;
                        return HackOutput::key("Esc", false);
                    }
                    return HackOutput {
                        active: true,
                        key_tap: None,
                        scan_code: None,
                        cursor_mode: CursorMode::Relative3DCamera,
                        clear_barrier_wait: false,
                        using_manual_solver: false,
                    };
                }
                self.elapsed_in_hack_s += dt;
                if !self.cipher_sent {
                    self.cipher_sent = true;
                    let key = if keybinds.cipher_hotkey.trim().is_empty() {
                        "Y"
                    } else {
                        keybinds.cipher_hotkey.trim()
                    };
                    return HackOutput::key(key, false);
                }
                HackOutput {
                    active: true,
                    key_tap: None,
                    scan_code: None,
                    cursor_mode: CursorMode::Relative3DCamera,
                    clear_barrier_wait: false,
                    using_manual_solver: false,
                }
            }

            HackMode::ManualSolverOnly => self.step_manual_solver(dt, obs),

            HackMode::AutoCipherWithFallback => {
                if effectively_blocked {
                    self.fallback_latched = true;
                } else if !self.fallback_latched {
                    self.elapsed_in_hack_s += dt;
                    if !self.cipher_sent {
                        self.cipher_sent = true;
                        let key = if keybinds.cipher_hotkey.trim().is_empty() {
                            "Y"
                        } else {
                            keybinds.cipher_hotkey.trim()
                        };
                        return HackOutput::key(key, false);
                    }
                    if self.elapsed_in_hack_s > CIPHER_FALLBACK_TIMEOUT_S {
                        self.fallback_latched = true;
                    } else {
                        return HackOutput {
                            active: true,
                            key_tap: None,
                            scan_code: None,
                            cursor_mode: CursorMode::Relative3DCamera,
                            clear_barrier_wait: false,
                            using_manual_solver: false,
                        };
                    }
                }
                self.step_manual_solver(dt, obs)
            }
        }
    }

    fn step_manual_solver(&mut self, dt: f32, obs: &MinigameObservation) -> HackOutput {
        match obs {
            MinigameObservation::Grineer(g_obs) => {
                let toggled_mask = g_obs
                    .pins
                    .iter()
                    .take(16)
                    .enumerate()
                    .fold(0u16, |acc, (i, p)| acc | (u16::from(p.toggled) << i));
                if toggled_mask != self.last_grineer_toggled_mask {
                    self.grineer_cooldown_s = 0.0;
                    self.last_grineer_toggled_mask = toggled_mask;
                }
                if self.grineer_cooldown_s > 0.0 {
                    self.grineer_cooldown_s = (self.grineer_cooldown_s - dt).max(0.0);
                    return HackOutput {
                        active: true,
                        key_tap: None,
                        scan_code: None,
                        cursor_mode: CursorMode::Relative3DCamera,
                        clear_barrier_wait: false,
                        using_manual_solver: true,
                    };
                }
                let step = solve_grineer_step(g_obs);
                if step.press_space {
                    self.grineer_cooldown_s = 0.075;
                    return HackOutput::key("Space", true);
                }
                HackOutput {
                    active: true,
                    key_tap: None,
                    scan_code: None,
                    cursor_mode: CursorMode::Relative3DCamera,
                    clear_barrier_wait: false,
                    using_manual_solver: true,
                }
            }

            MinigameObservation::Corpus { masks, centers } => {
                if *masks != self.last_corpus_masks {
                    self.corpus_click_cooldown_s = 0.0;
                    self.last_corpus_masks = *masks;
                }
                if self.corpus_click_cooldown_s > 0.0 {
                    self.corpus_click_cooldown_s = (self.corpus_click_cooldown_s - dt).max(0.0);
                    let cursor_mode = match self.last_cursor_hover {
                        Some([norm_x, norm_y]) => CursorMode::AbsoluteUiCursor {
                            norm_x,
                            norm_y,
                            click_left: false,
                            click_right: false,
                        },
                        None => CursorMode::Relative3DCamera,
                    };
                    return HackOutput {
                        active: true,
                        key_tap: None,
                        scan_code: None,
                        cursor_mode,
                        clear_barrier_wait: false,
                        using_manual_solver: true,
                    };
                }
                if let Some(cmd) = solve_corpus_step(masks, centers) {
                    if let CursorMode::AbsoluteUiCursor { norm_x, norm_y, .. } = cmd {
                        self.last_cursor_hover = Some([norm_x, norm_y]);
                    }
                    self.corpus_click_cooldown_s = 0.055;
                    return HackOutput {
                        active: true,
                        key_tap: None,
                        scan_code: None,
                        cursor_mode: cmd,
                        clear_barrier_wait: false,
                        using_manual_solver: true,
                    };
                }
                HackOutput {
                    active: true,
                    key_tap: None,
                    scan_code: None,
                    cursor_mode: CursorMode::Relative3DCamera,
                    clear_barrier_wait: false,
                    using_manual_solver: true,
                }
            }

            MinigameObservation::Narmer(n_obs) => {
                let conn_mask = n_obs
                    .nodes
                    .iter()
                    .take(16)
                    .enumerate()
                    .fold(0u16, |acc, (i, n)| acc | (u16::from(n.connected) << i));
                if conn_mask != self.last_narmer_connected_mask {
                    self.narmer_click_cooldown_s = 0.0;
                    self.last_narmer_connected_mask = conn_mask;
                }
                let mut cursor_mode = solve_narmer_step(n_obs).unwrap_or(CursorMode::Relative3DCamera);
                if self.narmer_click_cooldown_s > 0.0 {
                    self.narmer_click_cooldown_s = (self.narmer_click_cooldown_s - dt).max(0.0);
                    if let CursorMode::AbsoluteUiCursor { click_left, .. } = &mut cursor_mode {
                        *click_left = false;
                    }
                } else if matches!(
                    cursor_mode,
                    CursorMode::AbsoluteUiCursor {
                        click_left: true,
                        ..
                    }
                ) {
                    self.narmer_click_cooldown_s = 0.060;
                }
                HackOutput {
                    active: true,
                    key_tap: None,
                    scan_code: None,
                    cursor_mode,
                    clear_barrier_wait: false,
                    using_manual_solver: true,
                }
            }

            MinigameObservation::None => HackOutput {
                active: true,
                key_tap: None,
                scan_code: None,
                cursor_mode: CursorMode::Relative3DCamera,
                clear_barrier_wait: false,
                using_manual_solver: true,
            },
        }
    }
}

// ── ConsoleSolverWorker & ConsoleHackingWorker (ADR-0022) ────────────────────────────────────────

/// Local POD mirror of `wf_proto::workers::WorkerId` (collapses during Integration Wiring).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkerId {
    Parkour,
    Operator,
    Titania,
    Wukong,
    Archwing,
    KDrive,
    Sharkwing,
    Volt,
    Gauss,
    Nova,
    Zephyr,
    ConsoleCipher,
    ConsoleGrineer,
    ConsoleCorpus,
    ConsoleNarmer,
    ModalStarChart,
    ModalVariantPicker,
    ModalEndlessVote,
    ModalHubBounty,
    ModalCinematicSkip,
    ModalRevive,
    WorldBarrier,
}

/// Unified console modal observation passed to [`ConsoleSolverWorker`] and [`ConsoleHackingWorker`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModalObservation {
    pub modal: UiModalState,
    pub mode: HackMode,
    pub cipher_hotkey: String,
    pub minigame: MinigameObservation,
    /// Explicit solver-failure or lease-timeout signal triggering `Auto -> Cipher` fallback.
    pub solver_failed: bool,
}

/// Deterministic console-hacking worker contract (ADR-0022).
pub trait ConsoleSolverWorker: Send + Sync {
    fn id(&self) -> WorkerId;
    fn step(&mut self, obs: &ModalObservation, now_s: f64) -> HackOutput;
}

/// Default manual-solver timeout (`s`) before `ConsoleHackingWorker` triggers `Auto -> Cipher` fallback.
pub const CONSOLE_SOLVER_TIMEOUT_S: f64 = 12.0;

#[inline]
fn idle_active_output(using_manual_solver: bool, cursor_mode: CursorMode) -> HackOutput {
    HackOutput {
        active: true,
        key_tap: None,
        scan_code: None,
        cursor_mode,
        clear_barrier_wait: false,
        using_manual_solver,
    }
}

#[inline]
fn resolved_cipher_hotkey(obs: &ModalObservation) -> &str {
    let trimmed = obs.cipher_hotkey.trim();
    if trimmed.is_empty() {
        "Y"
    } else {
        trimmed
    }
}

/// Emits the configured cipher hotkey (`[Y]` by default) once per console session.
#[derive(Clone, Debug, Default)]
pub struct CipherSolverWorker {
    started_s: Option<f64>,
    cipher_sent: bool,
    cancel_sent: bool,
}

impl CipherSolverWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn elapsed_s(&self, now_s: f64) -> f64 {
        self.started_s.map_or(0.0, |t0| (now_s - t0).max(0.0))
    }
}

impl ConsoleSolverWorker for CipherSolverWorker {
    fn id(&self) -> WorkerId {
        WorkerId::ConsoleCipher
    }

    fn step(&mut self, obs: &ModalObservation, now_s: f64) -> HackOutput {
        let UiModalState::ConsoleHack {
            faction,
            ciphers_blocked,
        } = obs.modal
        else {
            let was_active = self.started_s.is_some();
            self.reset();
            return HackOutput::inactive(was_active);
        };

        let t0 = *self.started_s.get_or_insert(now_s);
        let effectively_blocked = ciphers_blocked || faction == HackFaction::Narmer;
        let timed_out = (now_s - t0) > f64::from(CIPHER_FALLBACK_TIMEOUT_S);

        if effectively_blocked || (obs.mode == HackMode::CipherOnly && timed_out) {
            if !self.cancel_sent {
                self.cancel_sent = true;
                return HackOutput::key("Esc", false);
            }
            return idle_active_output(false, CursorMode::Relative3DCamera);
        }

        if !self.cipher_sent {
            self.cipher_sent = true;
            return HackOutput::key(resolved_cipher_hotkey(obs), false);
        }
        idle_active_output(false, CursorMode::Relative3DCamera)
    }
}

/// Deterministic Grineer/Orokin rotor timing worker wrapping [`solve_grineer_step`].
#[derive(Clone, Debug, Default)]
pub struct GrineerSolverWorker {
    cooldown_until_s: f64,
    last_toggled_mask: u16,
}

impl GrineerSolverWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

impl ConsoleSolverWorker for GrineerSolverWorker {
    fn id(&self) -> WorkerId {
        WorkerId::ConsoleGrineer
    }

    fn step(&mut self, obs: &ModalObservation, now_s: f64) -> HackOutput {
        let MinigameObservation::Grineer(ref g_obs) = obs.minigame else {
            return idle_active_output(true, CursorMode::Relative3DCamera);
        };
        let toggled_mask = g_obs
            .pins
            .iter()
            .take(16)
            .enumerate()
            .fold(0u16, |acc, (i, p)| acc | (u16::from(p.toggled) << i));
        if toggled_mask != self.last_toggled_mask {
            self.cooldown_until_s = 0.0;
            self.last_toggled_mask = toggled_mask;
        }
        if now_s < self.cooldown_until_s {
            return idle_active_output(true, CursorMode::Relative3DCamera);
        }
        if solve_grineer_step(g_obs).press_space {
            self.cooldown_until_s = now_s + 0.075;
            return HackOutput::key("Space", true);
        }
        idle_active_output(true, CursorMode::Relative3DCamera)
    }
}

/// Deterministic Corpus 7-hex DFS worker wrapping [`solve_corpus_step`].
#[derive(Clone, Debug, Default)]
pub struct CorpusSolverWorker {
    cooldown_until_s: f64,
    last_masks: [u8; 7],
    last_cursor_hover: Option<[f32; 2]>,
    last_unsolvable: bool,
}

impl CorpusSolverWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn last_unsolvable(&self) -> bool {
        self.last_unsolvable
    }
}

impl ConsoleSolverWorker for CorpusSolverWorker {
    fn id(&self) -> WorkerId {
        WorkerId::ConsoleCorpus
    }

    fn step(&mut self, obs: &ModalObservation, now_s: f64) -> HackOutput {
        let MinigameObservation::Corpus { masks, centers } = obs.minigame else {
            self.last_unsolvable = false;
            return idle_active_output(true, CursorMode::Relative3DCamera);
        };
        if masks != self.last_masks {
            self.cooldown_until_s = 0.0;
            self.last_masks = masks;
        }
        if now_s < self.cooldown_until_s {
            let cursor_mode = match self.last_cursor_hover {
                Some([norm_x, norm_y]) => CursorMode::AbsoluteUiCursor {
                    norm_x,
                    norm_y,
                    click_left: false,
                    click_right: false,
                },
                None => CursorMode::Relative3DCamera,
            };
            return idle_active_output(true, cursor_mode);
        }
        if let Some(cmd) = solve_corpus_step(&masks, &centers) {
            self.last_unsolvable = false;
            if let CursorMode::AbsoluteUiCursor { norm_x, norm_y, .. } = cmd {
                self.last_cursor_hover = Some([norm_x, norm_y]);
            }
            self.cooldown_until_s = now_s + 0.055;
            return idle_active_output(true, cmd);
        }
        self.last_unsolvable = !is_corpus_solved(&masks);
        idle_active_output(true, CursorMode::Relative3DCamera)
    }
}

/// Deterministic Narmer mirror-cursor worker wrapping [`solve_narmer_step`].
#[derive(Clone, Debug, Default)]
pub struct NarmerSolverWorker {
    cooldown_until_s: f64,
    last_connected_mask: u16,
}

impl NarmerSolverWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

impl ConsoleSolverWorker for NarmerSolverWorker {
    fn id(&self) -> WorkerId {
        WorkerId::ConsoleNarmer
    }

    fn step(&mut self, obs: &ModalObservation, now_s: f64) -> HackOutput {
        let MinigameObservation::Narmer(ref n_obs) = obs.minigame else {
            return idle_active_output(true, CursorMode::Relative3DCamera);
        };
        let conn_mask = n_obs
            .nodes
            .iter()
            .take(16)
            .enumerate()
            .fold(0u16, |acc, (i, n)| acc | (u16::from(n.connected) << i));
        if conn_mask != self.last_connected_mask {
            self.cooldown_until_s = 0.0;
            self.last_connected_mask = conn_mask;
        }
        let mut cursor_mode = solve_narmer_step(n_obs).unwrap_or(CursorMode::Relative3DCamera);
        if now_s < self.cooldown_until_s {
            if let CursorMode::AbsoluteUiCursor { click_left, .. } = &mut cursor_mode {
                *click_left = false;
            }
        } else if matches!(
            cursor_mode,
            CursorMode::AbsoluteUiCursor {
                click_left: true,
                ..
            }
        ) {
            self.cooldown_until_s = now_s + 0.060;
        }
        idle_active_output(true, cursor_mode)
    }
}

/// Faction-routing console dispatcher with `Auto -> Cipher` fallback on solver failure or timeout.
#[derive(Clone, Debug)]
pub struct ConsoleHackingWorker {
    cipher: CipherSolverWorker,
    grineer: GrineerSolverWorker,
    corpus: CorpusSolverWorker,
    narmer: NarmerSolverWorker,
    in_console_hack: bool,
    hack_started_s: Option<f64>,
    active_worker: Option<WorkerId>,
    cipher_fallback_to_manual: bool,
    solver_fallback_to_cipher: bool,
    cancel_sent: bool,
    solver_timeout_s: f64,
}

impl Default for ConsoleHackingWorker {
    fn default() -> Self {
        Self {
            cipher: CipherSolverWorker::new(),
            grineer: GrineerSolverWorker::new(),
            corpus: CorpusSolverWorker::new(),
            narmer: NarmerSolverWorker::new(),
            in_console_hack: false,
            hack_started_s: None,
            active_worker: None,
            cipher_fallback_to_manual: false,
            solver_fallback_to_cipher: false,
            cancel_sent: false,
            solver_timeout_s: CONSOLE_SOLVER_TIMEOUT_S,
        }
    }
}

impl ConsoleHackingWorker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        let timeout = self.solver_timeout_s;
        *self = Self::default();
        self.solver_timeout_s = timeout;
    }

    pub fn active_worker(&self) -> Option<WorkerId> {
        self.active_worker
    }

    pub fn step(&mut self, obs: &ModalObservation, now_s: f64) -> HackOutput {
        let UiModalState::ConsoleHack {
            faction,
            ciphers_blocked,
        } = obs.modal
        else {
            let just_exited = self.in_console_hack;
            if just_exited {
                self.reset();
            }
            return HackOutput::inactive(just_exited);
        };

        self.in_console_hack = true;
        let t0 = *self.hack_started_s.get_or_insert(now_s);
        let effectively_blocked = ciphers_blocked || faction == HackFaction::Narmer;
        let solver_timed_out = (now_s - t0) >= self.solver_timeout_s;

        if obs.mode == HackMode::CipherOnly {
            self.active_worker = Some(self.cipher.id());
            return self.cipher.step(obs, now_s);
        }

        // Solver failure or lease timeout: fall back `Auto -> Cipher` when allowed, else bail with `Esc`.
        if obs.solver_failed || solver_timed_out || self.solver_fallback_to_cipher {
            if !effectively_blocked {
                if !self.solver_fallback_to_cipher {
                    self.solver_fallback_to_cipher = true;
                    self.cipher.reset();
                }
                self.active_worker = Some(self.cipher.id());
                return self.cipher.step(obs, now_s);
            }
            if !self.cancel_sent {
                self.cancel_sent = true;
                return HackOutput::key("Esc", false);
            }
            return idle_active_output(false, CursorMode::Relative3DCamera);
        }

        // `AutoCipherWithFallback`: try Cipher first when allowed, then fall back to faction manual solver.
        if obs.mode == HackMode::AutoCipherWithFallback && !self.cipher_fallback_to_manual {
            if effectively_blocked {
                self.cipher_fallback_to_manual = true;
            } else {
                self.active_worker = Some(self.cipher.id());
                let out = self.cipher.step(obs, now_s);
                if self.cipher.elapsed_s(now_s) <= f64::from(CIPHER_FALLBACK_TIMEOUT_S) {
                    return out;
                }
                self.cipher_fallback_to_manual = true;
            }
        }

        // Dispatch to faction manual solver.
        let out = match faction {
            HackFaction::Grineer => {
                self.active_worker = Some(self.grineer.id());
                self.grineer.step(obs, now_s)
            }
            HackFaction::Corpus => {
                self.active_worker = Some(self.corpus.id());
                let res = self.corpus.step(obs, now_s);
                if self.corpus.last_unsolvable() && !effectively_blocked {
                    self.solver_fallback_to_cipher = true;
                    self.cipher.reset();
                    self.active_worker = Some(self.cipher.id());
                    return self.cipher.step(obs, now_s);
                }
                res
            }
            HackFaction::Narmer => {
                self.active_worker = Some(self.narmer.id());
                self.narmer.step(obs, now_s)
            }
            HackFaction::Unknown => {
                if !effectively_blocked {
                    self.solver_fallback_to_cipher = true;
                    self.cipher.reset();
                    self.active_worker = Some(self.cipher.id());
                    return self.cipher.step(obs, now_s);
                }
                self.active_worker = None;
                idle_active_output(true, CursorMode::Relative3DCamera)
            }
        };
        out
    }
}

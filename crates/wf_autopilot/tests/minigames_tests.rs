use std::f32::consts::{PI, TAU};
use std::time::Instant;

use wf_autopilot::minigames::{
    default_corpus_hex_centers, is_corpus_solved, narmer_mirror_coords, rotate_hex_mask_cw,
    scancode_for_key_name, solve_corpus_board, solve_grineer_step, solve_narmer_step,
    CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker,
    GrineerObservation, GrineerPin, GrineerSolverWorker, HackController, MinigameObservation,
    ModalObservation, NarmerNode, NarmerObservation, NarmerSolverWorker, WorkerId,
    CIPHER_FALLBACK_TIMEOUT_S, GRINEER_HIT_TOLERANCE_RAD,
};
use wf_proto::{CursorMode, HackFaction, HackMode, KeybindsConfig, UiModalState};

/// Deterministic SplitMix64 PRNG for reproducible randomized puzzle suites.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range_usize(&mut self, lo: usize, hi_excl: usize) -> usize {
        lo + (self.next_u64() as usize % (hi_excl - lo))
    }

    fn f32_01(&mut self) -> f32 {
        ((self.next_u64() >> 40) as u32) as f32 / ((1u32 << 24) as f32)
    }
}

fn wrap_diff(a: f32, b: f32) -> f32 {
    (a - b + PI).rem_euclid(TAU) - PI
}

#[test]
fn randomized_50_grineer_wheels_solve_100_percent_with_zero_untoggles() {
    let mut rng = Rng::new(0x66_67_68_69_DEAD_BEEF);

    for case_idx in 0..50 {
        let pin_count = 3 + (case_idx % 6); // cycles 3..=8 pins uniformly across 50 wheels
        // Choose distinct octant slots (0..8) with slight realistic jitter, shuffled.
        let mut slots: Vec<usize> = (0..8).collect();
        for i in (1..8).rev() {
            let j = rng.range_usize(0, i + 1);
            slots.swap(i, j);
        }
        slots.truncate(pin_count);
        slots.sort_unstable();

        let mut pins: Vec<GrineerPin> = slots
            .iter()
            .map(|&s| {
                let base = (s as f32) * (TAU / 8.0) - PI * 0.5;
                let jitter = (rng.f32_01() - 0.5) * 0.06;
                GrineerPin {
                    angle_rad: base + jitter,
                    toggled: false,
                }
            })
            .collect();

        let mut needle = rng.f32_01() * TAU - PI;
        let speed = 2.6 + rng.f32_01() * 2.6; // 2.6..5.2 rad/s (standard -> Sortie speed)
        let mut omega = if case_idx % 2 == 0 { speed } else { -speed };
        let latency_comp_s = 0.016 + rng.f32_01() * 0.022; // 16..38 ms transport + frame latency
        let dt_s = 1.0 / 120.0; // 120 Hz simulation ticks

        let mut solved = false;
        let mut space_presses = 0usize;

        for _tick in 0..(120 * 15) {
            if pins.iter().all(|p| p.toggled) {
                solved = true;
                break;
            }

            let obs = GrineerObservation {
                needle_angle_rad: needle,
                angular_vel_rad_s: omega,
                pins: pins.clone(),
                latency_comp_s,
            };
            let step = solve_grineer_step(&obs);

            if step.press_space {
                space_presses += 1;
                // Advance needle by latency_comp_s to model actual impact instant inside Warframe!
                let impact_angle = needle + omega * latency_comp_s;
                let (closest_idx, closest_err) = pins
                    .iter()
                    .enumerate()
                    .map(|(idx, p)| (idx, wrap_diff(impact_angle, p.angle_rad).abs()))
                    .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
                    .expect("non-empty pins");

                assert!(
                    closest_err <= GRINEER_HIT_TOLERANCE_RAD + 1e-4,
                    "wheel #{case_idx}: Space fired at err={closest_err:.4} rad (> tol)"
                );
                assert!(
                    !pins[closest_idx].toggled,
                    "wheel #{case_idx}: accidental un-toggle of already locked pin #{closest_idx}!"
                );

                pins[closest_idx].toggled = true;
                // Warframe reverses rotor direction (and slightly accelerates) after each pin hit.
                omega = -omega * 1.03;
            }

            needle = (needle + omega * dt_s + PI).rem_euclid(TAU) - PI;
        }

        assert!(solved, "wheel #{case_idx} failed to solve within 15 s");
        assert_eq!(
            space_presses, pin_count,
            "wheel #{case_idx} must take exactly {pin_count} Space presses, got {space_presses}"
        );
    }
}

#[test]
fn grineer_solver_never_fires_when_sweeping_across_toggled_pins() {
    let pins = vec![
        GrineerPin { angle_rad: 0.0, toggled: true },
        GrineerPin { angle_rad: PI * 0.5, toggled: true },
        GrineerPin { angle_rad: PI, toggled: false },
    ];
    for i in -30..=30 {
        let needle = (i as f32) * 0.01;
        let obs = GrineerObservation {
            needle_angle_rad: needle,
            angular_vel_rad_s: 3.5,
            pins: pins.clone(),
            latency_comp_s: 0.020,
        };
        let step = solve_grineer_step(&obs);
        assert!(
            !step.press_space,
            "must never press Space near toggled pin at needle={needle}"
        );
    }
}

/// Shared internal undirected edges of the 7-hex Corpus grid: `(tile_a, dir_a, tile_b, dir_b)`.
const INTERNAL_EDGES: [(usize, u8, usize, u8); 12] = [
    // 6 radial spokes from center (0) to outer ring (1..=6)
    (0, 0, 1, 3),
    (0, 1, 2, 4),
    (0, 2, 3, 5),
    (0, 3, 4, 0),
    (0, 4, 5, 1),
    (0, 5, 6, 2),
    // 6 outer ring borders between clockwise neighbors
    (1, 2, 2, 5),
    (2, 3, 3, 0),
    (3, 4, 4, 1),
    (4, 5, 5, 2),
    (5, 0, 6, 3),
    (6, 1, 1, 4),
];

fn generate_connected_corpus_board(rng: &mut Rng, force_hub_deg: Option<usize>) -> [u8; 7] {
    let mut masks = [0u8; 7];
    let mut connected = [false; 7];
    connected[0] = true;

    if let Some(hub_deg) = force_hub_deg {
        // Connect `hub_deg` (3 or 4) radial spokes from center tile 0 first.
        let mut spokes: Vec<usize> = (0..6).collect();
        for i in (1..6).rev() {
            let j = rng.range_usize(0, i + 1);
            spokes.swap(i, j);
        }
        for &s in spokes.iter().take(hub_deg) {
            let (ta, da, tb, db) = INTERNAL_EDGES[s];
            masks[ta] |= 1 << da;
            masks[tb] |= 1 << db;
            connected[tb] = true;
        }
    }

    // Grow a random connected spanning subgraph of size 5..=7 tiles, plus 0..=2 extra chord edges.
    let target_tiles = 5 + rng.range_usize(0, 3);
    while connected.iter().filter(|&&c| c).count() < target_tiles {
        let idx = rng.range_usize(0, INTERNAL_EDGES.len());
        let (ta, da, tb, db) = INTERNAL_EDGES[idx];
        if connected[ta] != connected[tb] {
            masks[ta] |= 1 << da;
            masks[tb] |= 1 << db;
            connected[ta] = true;
            connected[tb] = true;
        }
    }

    let extra_chords = rng.range_usize(0, 3);
    for _ in 0..extra_chords {
        let idx = rng.range_usize(0, INTERNAL_EDGES.len());
        let (ta, da, tb, db) = INTERNAL_EDGES[idx];
        if connected[ta] && connected[tb] {
            masks[ta] |= 1 << da;
            masks[tb] |= 1 << db;
        }
    }

    assert!(is_corpus_solved(&masks), "generated unscrambled board must be valid");
    masks
}

#[test]
fn randomized_50_corpus_7hex_boards_solve_under_5ms_total_with_ccw_shortcut() {
    let mut rng = Rng::new(0xC029_0577_1234_5678);
    let centers = default_corpus_hex_centers(16.0 / 9.0);

    let mut boards = Vec::with_capacity(50);
    for i in 0..50 {
        let hub = match i % 3 {
            0 => Some(3), // 3-way center hub
            1 => Some(4), // 4-way center hub
            _ => None,
        };
        let solved = generate_connected_corpus_board(&mut rng, hub);
        let mut scrambled = [0u8; 7];
        for t in 0..7 {
            let rot = rng.range_usize(0, 6) as u8;
            scrambled[t] = rotate_hex_mask_cw(solved[t], rot);
        }
        boards.push(scrambled);
    }

    let t0 = Instant::now();
    let mut saw_right_click_ccw = false;

    for (idx, scrambled) in boards.iter().enumerate() {
        let sol = solve_corpus_board(scrambled, &centers)
            .unwrap_or_else(|| panic!("Corpus board #{idx} failed to solve: {scrambled:?}"));

        assert!(
            is_corpus_solved(&sol.solved_masks),
            "Corpus board #{idx} produced invalid solved masks: {:?}",
            sol.solved_masks
        );
        assert!(
            sol.visited_nodes < 500,
            "Corpus board #{idx} visited {} nodes (expected < 500 with pruning)",
            sol.visited_nodes
        );

        // Replay the emitted left/right click plan onto `scrambled` and verify it lands on `solved_masks`!
        let mut replayed = *scrambled;
        let mut clicks_per_tile = [0usize; 7];
        for click in &sol.clicks {
            clicks_per_tile[click.tile_idx] += 1;
            let step = if click.clockwise { 1 } else { 5 };
            if !click.clockwise {
                saw_right_click_ccw = true;
                assert_eq!(
                    click.to_cursor_mode(),
                    CursorMode::AbsoluteUiCursor {
                        norm_x: centers[click.tile_idx][0],
                        norm_y: centers[click.tile_idx][1],
                        click_left: false,
                        click_right: true,
                    }
                );
            }
            replayed[click.tile_idx] = rotate_hex_mask_cw(replayed[click.tile_idx], step);
        }

        for (tile_idx, &count) in clicks_per_tile.iter().enumerate() {
            assert!(
                count <= 3,
                "tile #{tile_idx} in board #{idx} used {count} clicks (> 3; CCW right-click shortcut missed!)"
            );
        }
        assert!(
            is_corpus_solved(&replayed),
            "Corpus board #{idx} click plan replay did not solve board"
        );
    }

    let elapsed = t0.elapsed();
    assert!(
        saw_right_click_ccw,
        "expected CCW right-click shortcut to be exercised across 50 scrambled boards"
    );
    assert!(
        elapsed.as_secs_f64() * 1000.0 < 5.0,
        "50 Corpus boards took {:.3} ms (budget < 5.0 ms)",
        elapsed.as_secs_f64() * 1000.0
    );
}

#[test]
fn corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed() {
    let centers = default_corpus_hex_centers(16.0 / 9.0);
    // Solved pair: center (0) edge 0 <-> top tile (1) edge 3 (`0b001000`).
    // Rotate tile 1 by +1 CW (`0b010000`) so it needs +5 CW == 1 CCW right-click to return to edge 3!
    let mut board = [0u8; 7];
    board[0] = 1 << 0;
    board[1] = rotate_hex_mask_cw(1 << 3, 1);

    let sol = solve_corpus_board(&board, &centers).expect("valid 2-tile board");
    assert_eq!(sol.clicks.len(), 1);
    assert_eq!(sol.clicks[0].tile_idx, 1);
    assert!(!sol.clicks[0].clockwise, "5 CW steps must become 1 CCW right-click");
}

#[test]
fn narmer_mirror_solver_reflects_coordinates_and_aligns_before_clicking() {
    let mirrored = narmer_mirror_coords(0.22, 0.78);
    assert!((mirrored[0] - 0.78).abs() < 1e-6 && (mirrored[1] - 0.22).abs() < 1e-6);

    let nodes = vec![
        NarmerNode { norm_x: 0.30, norm_y: 0.65, connected: true },
        NarmerNode { norm_x: 0.25, norm_y: 0.75, connected: false },
    ];

    // Unaligned during mirrored phase -> moves real cursor to (0.75, 0.25) WITHOUT clicking yet.
    let obs_moving = NarmerObservation {
        cursor_norm: Some([0.50, 0.50]),
        mirrored: true,
        nodes: nodes.clone(),
        align_tol: 0.025,
    };
    let cmd_move = solve_narmer_step(&obs_moving).expect("active node");
    assert_eq!(
        cmd_move,
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.75,
            norm_y: 0.25,
            click_left: false,
            click_right: false,
        }
    );

    // Aligned within tolerance -> clicks left at mirrored coordinates (0.75, 0.25).
    let obs_aligned = NarmerObservation {
        cursor_norm: Some([0.745, 0.255]),
        mirrored: true,
        nodes,
        align_tol: 0.025,
    };
    let cmd_click = solve_narmer_step(&obs_aligned).expect("active node");
    assert_eq!(
        cmd_click,
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.75,
            norm_y: 0.25,
            click_left: true,
            click_right: false,
        }
    );
}

#[test]
fn hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() {
    let mut keybinds = KeybindsConfig::default();
    keybinds.cipher_hotkey = "Y".into();
    let centers = default_corpus_hex_centers(16.0 / 9.0);

    let mut corpus_board = [0u8; 7];
    corpus_board[0] = 1 << 0;
    corpus_board[1] = rotate_hex_mask_cw(1 << 3, 1); // 1 CCW right-click to solve
    let corpus_obs = MinigameObservation::Corpus {
        masks: corpus_board,
        centers,
    };

    // 1. AutoCipherWithFallback when ciphers_blocked == false:
    //    Frame 0 presses "Y" immediately, then after > 0.45 s without modal closing falls back to manual solver!
    let mut ctrl = HackController::new();
    let modal_corpus = UiModalState::ConsoleHack {
        faction: HackFaction::Corpus,
        ciphers_blocked: false,
    };

    let out0 = ctrl.step(
        modal_corpus,
        HackMode::AutoCipherWithFallback,
        &keybinds,
        0.016,
        &corpus_obs,
    );
    assert!(out0.active);
    assert_eq!(out0.key_tap.as_deref(), Some("Y"));
    assert_eq!(out0.scan_code, scancode_for_key_name("Y"));
    assert!(!out0.using_manual_solver);

    // Still inside 0.45 s window -> waiting for cipher, has not fallen back yet.
    let out_wait = ctrl.step(
        modal_corpus,
        HackMode::AutoCipherWithFallback,
        &keybinds,
        0.20,
        &corpus_obs,
    );
    assert!(!out_wait.using_manual_solver);
    assert_eq!(out_wait.key_tap, None);

    // Crosses > CIPHER_FALLBACK_TIMEOUT_S (0.45 s) -> automatically latches fallback to manual solver!
    let out_fallback = ctrl.step(
        modal_corpus,
        HackMode::AutoCipherWithFallback,
        &keybinds,
        CIPHER_FALLBACK_TIMEOUT_S,
        &corpus_obs,
    );
    assert!(out_fallback.using_manual_solver);
    assert!(matches!(
        out_fallback.cursor_mode,
        CursorMode::AbsoluteUiCursor { click_right: true, .. }
    ));

    // Exiting ConsoleHack -> UiModalState::None immediately restores Relative3DCamera and clears barrier wait!
    let out_exit = ctrl.step(
        UiModalState::None,
        HackMode::AutoCipherWithFallback,
        &keybinds,
        0.016,
        &MinigameObservation::None,
    );
    assert!(!out_exit.active);
    assert_eq!(out_exit.cursor_mode, CursorMode::Relative3DCamera);
    assert!(
        out_exit.clear_barrier_wait,
        "exiting ConsoleHack must signal clear_barrier_wait"
    );

    // Next normal gameplay tick does not repeat clear_barrier_wait.
    let out_idle = ctrl.step(
        UiModalState::None,
        HackMode::AutoCipherWithFallback,
        &keybinds,
        0.016,
        &MinigameObservation::None,
    );
    assert!(!out_idle.clear_barrier_wait);
    assert_eq!(out_idle.cursor_mode, CursorMode::Relative3DCamera);

    // 2. AutoCipherWithFallback on Sortie/Nightmare (`ciphers_blocked: true`) skips "Y" immediately!
    let out_blocked = ctrl.step(
        UiModalState::ConsoleHack {
            faction: HackFaction::Corpus,
            ciphers_blocked: true,
        },
        HackMode::AutoCipherWithFallback,
        &keybinds,
        0.016,
        &corpus_obs,
    );
    assert_eq!(out_blocked.key_tap, None, "must not press Y when ciphers_blocked");
    assert!(out_blocked.using_manual_solver);

    // 3. AutoCipherWithFallback on HackFaction::Narmer ALWAYS skips "Y" immediately even if ciphers_blocked == false!
    ctrl.reset();
    let narmer_obs = MinigameObservation::Narmer(NarmerObservation {
        cursor_norm: None,
        mirrored: true,
        nodes: vec![NarmerNode {
            norm_x: 0.20,
            norm_y: 0.30,
            connected: false,
        }],
        align_tol: 0.025,
    });
    let out_narmer = ctrl.step(
        UiModalState::ConsoleHack {
            faction: HackFaction::Narmer,
            ciphers_blocked: false,
        },
        HackMode::AutoCipherWithFallback,
        &keybinds,
        0.016,
        &narmer_obs,
    );
    assert_eq!(out_narmer.key_tap, None, "Narmer must never waste time pressing Y");
    assert!(out_narmer.using_manual_solver);
    assert_eq!(
        out_narmer.cursor_mode,
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.80,
            norm_y: 0.70,
            click_left: true,
            click_right: false,
        }
    );

    // 4. CipherOnly cancels with "Esc" when blocked!
    ctrl.reset();
    let out_cipher_only_blocked = ctrl.step(
        UiModalState::ConsoleHack {
            faction: HackFaction::Grineer,
            ciphers_blocked: true,
        },
        HackMode::CipherOnly,
        &keybinds,
        0.016,
        &MinigameObservation::None,
    );
    assert_eq!(out_cipher_only_blocked.key_tap.as_deref(), Some("Esc"));
    assert!(!out_cipher_only_blocked.using_manual_solver);

    // 5. ManualSolverOnly NEVER presses "Y" even when ciphers_blocked == false!
    ctrl.reset();
    let grineer_obs = MinigameObservation::Grineer(GrineerObservation {
        needle_angle_rad: 0.0,
        angular_vel_rad_s: 3.0,
        pins: vec![GrineerPin {
            angle_rad: 0.06,
            toggled: false,
        }],
        latency_comp_s: 0.02,
    });
    let out_manual = ctrl.step(
        UiModalState::ConsoleHack {
            faction: HackFaction::Grineer,
            ciphers_blocked: false,
        },
        HackMode::ManualSolverOnly,
        &keybinds,
        0.016,
        &grineer_obs,
    );
    assert!(out_manual.using_manual_solver);
    assert_eq!(out_manual.key_tap.as_deref(), Some("Space"));
}

#[test]
fn console_solver_workers_expose_expected_ids_and_solve_each_faction() {
    let mut cipher = CipherSolverWorker::new();
    let mut grineer = GrineerSolverWorker::new();
    let mut corpus = CorpusSolverWorker::new();
    let mut narmer = NarmerSolverWorker::new();

    assert_eq!(cipher.id(), WorkerId::ConsoleCipher);
    assert_eq!(grineer.id(), WorkerId::ConsoleGrineer);
    assert_eq!(corpus.id(), WorkerId::ConsoleCorpus);
    assert_eq!(narmer.id(), WorkerId::ConsoleNarmer);

    // Cipher worker emits configured hotkey once.
    let obs_cipher = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Corpus,
            ciphers_blocked: false,
        },
        mode: HackMode::CipherOnly,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::None,
        solver_failed: false,
    };
    let c0 = cipher.step(&obs_cipher, 1.0);
    assert_eq!(c0.key_tap.as_deref(), Some("Y"));
    assert_eq!(cipher.step(&obs_cipher, 1.05).key_tap, None);

    // Grineer worker emits Space on pin crossing.
    let obs_grineer = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Grineer,
            ciphers_blocked: false,
        },
        mode: HackMode::ManualSolverOnly,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::Grineer(GrineerObservation {
            needle_angle_rad: 0.0,
            angular_vel_rad_s: 3.0,
            pins: vec![GrineerPin { angle_rad: 0.06, toggled: false }],
            latency_comp_s: 0.02,
        }),
        solver_failed: false,
    };
    let g0 = grineer.step(&obs_grineer, 1.0);
    assert!(g0.using_manual_solver);
    assert_eq!(g0.key_tap.as_deref(), Some("Space"));

    // Corpus worker emits CCW right-click on 5-CW-step tile.
    let centers = default_corpus_hex_centers(16.0 / 9.0);
    let mut board = [0u8; 7];
    board[0] = 1 << 0;
    board[1] = rotate_hex_mask_cw(1 << 3, 1);
    let obs_corpus = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Corpus,
            ciphers_blocked: false,
        },
        mode: HackMode::ManualSolverOnly,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::Corpus { masks: board, centers },
        solver_failed: false,
    };
    let co0 = corpus.step(&obs_corpus, 1.0);
    assert!(co0.using_manual_solver);
    assert!(matches!(
        co0.cursor_mode,
        CursorMode::AbsoluteUiCursor { click_right: true, .. }
    ));

    // Narmer worker reflects coordinates.
    let obs_narmer = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Narmer,
            ciphers_blocked: false,
        },
        mode: HackMode::ManualSolverOnly,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::Narmer(NarmerObservation {
            cursor_norm: None,
            mirrored: true,
            nodes: vec![NarmerNode { norm_x: 0.25, norm_y: 0.35, connected: false }],
            align_tol: 0.025,
        }),
        solver_failed: false,
    };
    let n0 = narmer.step(&obs_narmer, 1.0);
    assert!(n0.using_manual_solver);
    assert_eq!(
        n0.cursor_mode,
        CursorMode::AbsoluteUiCursor {
            norm_x: 0.75,
            norm_y: 0.65,
            click_left: true,
            click_right: false,
        }
    );
}

#[test]
fn console_hacking_worker_routes_by_faction_and_falls_back_auto_to_cipher_on_solver_failure() {
    let mut dispatcher = ConsoleHackingWorker::new();
    let centers = default_corpus_hex_centers(16.0 / 9.0);

    // 1. Routes Grineer -> ConsoleGrineer in ManualSolverOnly mode.
    let obs_grineer = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Grineer,
            ciphers_blocked: false,
        },
        mode: HackMode::ManualSolverOnly,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::Grineer(GrineerObservation {
            needle_angle_rad: 0.0,
            angular_vel_rad_s: 3.0,
            pins: vec![GrineerPin { angle_rad: 0.06, toggled: false }],
            latency_comp_s: 0.02,
        }),
        solver_failed: false,
    };
    let out_g = dispatcher.step(&obs_grineer, 1.0);
    assert_eq!(dispatcher.active_worker(), Some(WorkerId::ConsoleGrineer));
    assert_eq!(out_g.key_tap.as_deref(), Some("Space"));

    // 2. Solver failure (Auto -> Cipher fallback): switches to ConsoleCipher and emits "Y"!
    let mut obs_failed = obs_grineer.clone();
    obs_failed.solver_failed = true;
    let out_fb = dispatcher.step(&obs_failed, 1.1);
    assert_eq!(dispatcher.active_worker(), Some(WorkerId::ConsoleCipher));
    assert_eq!(out_fb.key_tap.as_deref(), Some("Y"));
    assert!(!out_fb.using_manual_solver);

    // Exiting modal restores Relative3DCamera and clears active_worker + barrier wait.
    let obs_exit = ModalObservation::default();
    let out_exit = dispatcher.step(&obs_exit, 1.2);
    assert_eq!(dispatcher.active_worker(), None);
    assert!(out_exit.clear_barrier_wait);
    assert_eq!(out_exit.cursor_mode, CursorMode::Relative3DCamera);

    // 3. Unsolvable Corpus board triggers automatic Auto -> Cipher fallback ("Y").
    let unsolvable_board = [0x3F, 0x3F, 0x3F, 0x3F, 0x3F, 0x3F, 0x3F];
    let obs_unsolvable = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Corpus,
            ciphers_blocked: false,
        },
        mode: HackMode::ManualSolverOnly,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::Corpus {
            masks: unsolvable_board,
            centers,
        },
        solver_failed: false,
    };
    let out_unsolvable = dispatcher.step(&obs_unsolvable, 2.0);
    assert_eq!(dispatcher.active_worker(), Some(WorkerId::ConsoleCipher));
    assert_eq!(out_unsolvable.key_tap.as_deref(), Some("Y"));

    // 4. Narmer / ciphers_blocked NEVER press "Y"; routes to ConsoleNarmer and bails with "Esc" on failure.
    dispatcher.reset();
    let mut obs_narmer = ModalObservation {
        modal: UiModalState::ConsoleHack {
            faction: HackFaction::Narmer,
            ciphers_blocked: false,
        },
        mode: HackMode::AutoCipherWithFallback,
        cipher_hotkey: "Y".into(),
        minigame: MinigameObservation::Narmer(NarmerObservation {
            cursor_norm: None,
            mirrored: true,
            nodes: vec![NarmerNode { norm_x: 0.20, norm_y: 0.30, connected: false }],
            align_tol: 0.025,
        }),
        solver_failed: false,
    };
    let out_n = dispatcher.step(&obs_narmer, 3.0);
    assert_eq!(dispatcher.active_worker(), Some(WorkerId::ConsoleNarmer));
    assert_eq!(out_n.key_tap, None);
    assert!(out_n.using_manual_solver);

    obs_narmer.solver_failed = true;
    let out_n_fail = dispatcher.step(&obs_narmer, 3.2);
    assert_eq!(out_n_fail.key_tap.as_deref(), Some("Esc"));
}

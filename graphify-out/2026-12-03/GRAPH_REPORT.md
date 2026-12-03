# Graph Report - warframe-tools  (2026-12-03)

## Corpus Check
- 111 files · ~222,532 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2549 nodes · 6937 edges · 87 communities (81 shown, 6 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 207 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `a671ce2b`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- MovementProfile
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- Geometry
- types.ts
- CapabilityModel
- plan_mpc
- reader.rs
- geometry_audit.rs
- .new
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- capability_reader.rs
- arbiter_scurve.rs
- Rust overlay
- engine.rs
- capability_model_tests.rs
- tas_combat.rs
- replay_3d.rs
- replay_cmd.rs
- replay.rs
- warframe-tas/src/main.rs
- landscape/mod.rs
- AsyncReplayWriter
- escape.rs
- contracts.rs
- replay_inspector.rs
- AgentState
- TraceSummaryResponse
- root_cause.rs
- LoadoutPolicyDto
- vitals.rs
- devDependencies
- live.rs
- TasAction
- abilities.rs
- execute_reload
- ReplaySession
- compilerOptions
- SCurveCameraArbiter
- TasPlanner
- world_shims.rs
- Self
- TasWorldRef
- dev_api.rs
- KeySequencer
- plan_local_3d
- movement_diagnosis.rs
- minigames_tests.rs
- FakeMem
- tauri.conf.json
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)
- ReplayStore
- permissions
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- WalkCounters
- execute_input
- eelog.rs
- triage-labels.md
- Process
- Domain Docs
- PhysicsModel
- RgbaFrame
- capture_client_roi
- director/mod.rs
- minigames.rs
- ui_vision.rs
- test_sig_scanner.py
- ExportTests
- cs2_export.py
- entity_dump.py
- ProcessDiscoveryTests

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 93 edges
2. `plan_mpc()` - 45 edges
3. `DecisionFrame` - 43 edges
4. `TasPlanner` - 39 edges
5. `TasAction` - 38 edges
6. `TasWorldRef` - 35 edges
7. `SensedEntity` - 33 edges
8. `DynamicObstacle` - 32 edges
9. `draw_3d_viewport()` - 30 edges
10. `MovementProfile` - 30 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `load_wfs3()` --calls--> `replays_root()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_offline_bench.rs → crates/wf_replay/src/replay.rs
- `load_wfs3()` --calls--> `world_file_name()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_offline_bench.rs → crates/wf_replay/src/replay.rs
- `dyn_obs_near()` --references--> `DecisionFrame`  [EXTRACTED]
  apps/wf-dev/src/replay_cmd.rs → crates/wf_replay/src/replay.rs
- `handle_replay_audit()` --calls--> `audit_replay_dir()`  [INFERRED]
  apps/wf-dev/src/replay_geo.rs → crates/wf_replay/src/geometry_audit.rs

## Import Cycles
- None detected.

## Communities (87 total, 6 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "MovementProfile"
Cohesion: 0.09
Nodes (17): dot3(), dynamic_edge_penalty(), LandscapeGuidance, NavigationCorridor, normalize3(), RespawnPit, Option, Self (+9 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.10
Nodes (42): apply_ctrl(), execute_raycast(), run_elapsed(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest (+34 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "Geometry"
Cohesion: 0.07
Nodes (63): xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box(), conj() (+55 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (45): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchState(), normalizeStateResponse(), POLL_INTERVAL_MS, postCtrl(), postTune(), App() (+37 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.13
Nodes (12): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+4 more)

### Community 8 - "plan_mpc"
Cohesion: 0.11
Nodes (30): plan_mpc(), plan_mpc_detects_sloped_ramp_door_and_filters_closed_door_at_depth_1(), plan_mpc_filters_air_rolls_before_closed_door_leaf_within_3m(), plan_mpc_removes_wedged_in_contact_escape_fallback(), plan_mpc_selects_sprint_before_closed_door_leaf_within_3m(), plan_mpc_strictly_prefers_collision_free_branch_over_faster_wall_hit(), box_tris(), corridor_geom() (+22 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.15
Nodes (31): RouteWallClip, audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), box_tris(), ClearanceAcc, ClearanceCounts, d3() (+23 more)

### Community 11 - ".new"
Cohesion: 0.15
Nodes (19): BufWriter, analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), append_only_writer_recovers_after_crash_truncation(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_obstacles_fingerprint(), layer_visibility_maps_all_five_3d_layers() (+11 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.19
Nodes (9): HudWaypointConfig, HudWaypointStabilizer, is_reversed(), portal_passthrough_caches_projection_across_approach(), PortalPassthrough, Default, Option, Self (+1 more)

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (34): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+26 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "capability_reader.rs"
Cohesion: 0.09
Nodes (51): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+43 more)

### Community 18 - "arbiter_scurve.rs"
Cohesion: 0.38
Nodes (6): Option, TransitionGate, TransitionKind, TransitionStatus, TransitionStepOutput, FastPose

### Community 20 - "engine.rs"
Cohesion: 0.06
Nodes (72): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg() (+64 more)

### Community 21 - "capability_model_tests.rs"
Cohesion: 0.13
Nodes (7): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.05
Nodes (102): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+94 more)

### Community 24 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (21): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+13 more)

### Community 25 - "replay.rs"
Cohesion: 0.16
Nodes (39): aggregate_batch(), analyze_frames(), analyze_frames_with_geometry(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport, current_git_rev(), d3_pos() (+31 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.21
Nodes (10): cli_arg_value(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result, Self (+2 more)

### Community 27 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (37): should_use_sky_field(), AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack (+29 more)

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (48): AtomicU32, Box, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+40 more)

### Community 29 - "escape.rs"
Cohesion: 0.10
Nodes (25): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject, LandingTargetKind (+17 more)

### Community 30 - "contracts.rs"
Cohesion: 0.11
Nodes (14): FrameAbilityToggles, FrameKind, FrameSourceMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames(), locomotion_policy_effective_frame_and_ability_gating(), locomotion_policy_serde_defaults_and_roundtrip() (+6 more)

### Community 31 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 32 - "AgentState"
Cohesion: 0.08
Nodes (23): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, chasm_penalty(), closed_door_ahead(), filter_closed_door_cands(), interact_penalty() (+15 more)

### Community 33 - "TraceSummaryResponse"
Cohesion: 0.67
Nodes (3): build_trace_summary(), pct_f32(), TraceSummaryResponse

### Community 34 - "root_cause.rs"
Cohesion: 0.21
Nodes (11): HotspotGeometryContext, aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option (+3 more)

### Community 35 - "LoadoutPolicyDto"
Cohesion: 0.25
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (78): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+70 more)

### Community 40 - "TasAction"
Cohesion: 0.09
Nodes (26): commitment_duration_s(), generate(), Vec, generate(), Vec, allows_operator_profile(), approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked(), detect_medium() (+18 more)

### Community 41 - "abilities.rs"
Cohesion: 0.08
Nodes (12): AbilityBuildParams, DesyncCorrection, DesyncObserver, Default, Option, Self, should_cancel_gauss_rush(), step_kdrive_turn() (+4 more)

### Community 42 - "execute_reload"
Cohesion: 0.67
Nodes (3): execute_reload(), ReloadRequest, ReloadResponse

### Community 43 - "ReplaySession"
Cohesion: 0.22
Nodes (5): FinishContext, nearest_point_on_route(), nearest_point_on_route_projects_onto_segments(), ReplaySession, Option

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "SCurveCameraArbiter"
Cohesion: 0.14
Nodes (7): CursorModeStepOutput, pose_basis_from_matrix(), Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, CursorMode

### Community 46 - "TasPlanner"
Cohesion: 0.10
Nodes (26): air_field_does_not_thrash_near_local_goal(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), CommitmentState, ControlDirective, CorridorRebuildReason, dist_to_polyline(), distant_moving_target_does_not_thrash_air_field_or_commitment(), dynamics_signature() (+18 more)

### Community 47 - "world_shims.rs"
Cohesion: 0.29
Nodes (7): blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String

### Community 48 - "Self"
Cohesion: 0.17
Nodes (7): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Self

### Community 49 - "TasWorldRef"
Cohesion: 0.17
Nodes (14): clear_los_range_m(), find_wormhole_target(), AirField, step_archwing_6dof(), step_mpc_branch(), norm2(), norm3(), Default (+6 more)

### Community 50 - "dev_api.rs"
Cohesion: 0.12
Nodes (39): apply_tune_patch(), build_objects(), build_route(), build_state(), build_tune_map(), build_world(), capture_screen_region(), configured_port() (+31 more)

### Community 51 - "KeySequencer"
Cohesion: 0.10
Nodes (23): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix(), CameraBasis (+15 more)

### Community 52 - "plan_local_3d"
Cohesion: 0.08
Nodes (46): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), load_wfs3(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf, simulate_segment(), audit_corridor_clips() (+38 more)

### Community 53 - "movement_diagnosis.rs"
Cohesion: 0.09
Nodes (34): matrix_from_yaw_pitch(), build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger() (+26 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.29
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 64 - "3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)"
Cohesion: 0.04
Nodes (48): 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`), 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`), 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`), 3D Spatial Sector (`sec_X_Z`) — `[Используется]`, 4. Бой, директор миссий и компьютерное зрение (`wf_autopilot`, `warframe-tas`), 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`), 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`), ArcSlot (`runtime/arc_slot.rs`) — `[Используется]` (+40 more)

### Community 65 - "ReplayStore"
Cohesion: 0.14
Nodes (16): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option, Result (+8 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "WalkCounters"
Cohesion: 0.29
Nodes (7): build_trace_events(), build_trace_report(), http_trace_summary_samples_and_start_keep_work(), sample(), update_action_counters(), TraceEvent, WalkCounters

### Community 76 - "execute_input"
Cohesion: 0.22
Nodes (9): audit_route_3d(), execute_input(), key_to_scancode(), pt_aabb_dist(), Option, send_mouse_btn(), send_unicode_char(), InputRequest (+1 more)

### Community 78 - "eelog.rs"
Cohesion: 0.08
Nodes (30): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+22 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 92 - "RgbaFrame"
Cohesion: 0.19
Nodes (20): analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_narmer_observation(), find_warframe_window() (+12 more)

### Community 94 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.08
Nodes (50): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+42 more)

### Community 99 - "minigames.rs"
Cohesion: 0.13
Nodes (27): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin (+19 more)

### Community 105 - "ui_vision.rs"
Cohesion: 0.20
Nodes (14): BitmapInfoHeader, edit_distance(), find_ui_label(), gdi_capture_count(), normalize_ui_token(), ocr_scan_image_path(), OcrTextBox, poll_modal_vision_is_zero_cost_when_modal_is_none() (+6 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

## Knowledge Gaps
- **145 isolated node(s):** `MouseIn`, `KeyIn`, `MouseData`, `KeyData`, `WinRect` (+140 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **6 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `AgentState`, `MovementProfile`, `level_render.rs`, `TasAction`, `plan_mpc`, `geometry_audit.rs`, `execute_input`, `HudWaypointStabilizer`, `TasWorldRef`, `plan_local_3d`, `capability_model_tests.rs`, `tas_combat.rs`, `replay_3d.rs`, `movement_diagnosis.rs`, `landscape/mod.rs`, `escape.rs`?**
  _High betweenness centrality (0.113) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `geometry_audit.rs` to `level_render.rs`, `MovementProfile`, `Geometry`, `.new`, `execute_input`, `TasPlanner`, `TasWorldRef`, `engine.rs`, `plan_local_3d`, `replay_3d.rs`, `replay.rs`, `AsyncReplayWriter`?**
  _High betweenness centrality (0.054) - this node is a cross-community bridge._
- **Why does `WorldTopology` connect `engine.rs` to `MovementProfile`, `director/mod.rs`, `CapabilityModel`, `TasPlanner`, `TasWorldRef`, `landscape/mod.rs`, `contracts.rs`?**
  _High betweenness centrality (0.047) - this node is a cross-community bridge._
- **Are the 25 inferred relationships involving `plan_mpc()` (e.g. with `.plan_step_dt_inner()` and `clear_los_range_m()`) actually correct?**
  _`plan_mpc()` has 25 INFERRED edges - model-reasoned connections that need verification._
- **What connects `MouseIn`, `KeyIn`, `MouseData` to the rest of the system?**
  _145 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13352685050798258 - nodes in this community are weakly interconnected._
- **Should `MovementProfile` be split into smaller, more focused modules?**
  _Cohesion score 0.0851063829787234 - nodes in this community are weakly interconnected._
# Graph Report - warframe-tools  (2026-12-04)

## Corpus Check
- 149 files · ~282,475 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3215 nodes · 8523 edges · 116 communities (104 shown, 12 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 281 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `1e83c4fe`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- air_field.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- Geometry
- types.ts
- CapabilityModel
- Shared
- reader.rs
- geometry_audit.rs
- KeySequencer
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- capability_reader.rs
- ReplayStore
- Rust overlay
- engine.rs
- OverlaySnapshot
- tas_combat.rs
- replay_3d.rs
- ReplayApp
- DynamicObstacle
- warframe-tas/src/main.rs
- DecisionFrame
- AsyncReplayWriter
- escape.rs
- TabViews.tsx
- TasPlanner
- replay.rs
- dev_api.rs
- TasAction
- world_shims.rs
- vitals.rs
- devDependencies
- live.rs
- GuardTier
- generate_for_medium
- .default
- modal_worker.rs
- compilerOptions
- replay_inspector.rs
- replay_cmd.rs
- abilities.rs
- ReachabilityTable
- TasWorldRef
- landscape/mod.rs
- tas_arbiter.rs
- CinematicGuard
- NullifierGuard
- LocomotionStateDto
- movement_diagnosis.rs
- safety.rs
- FakeMem
- LocomotionCtx
- App.tsx
- GuardVerdict
- tauri.conf.json
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- Warframe Tools
- SensedEntity
- permissions
- GuardWorker
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- WorkerId
- eelog.rs
- triage-labels.md
- Option
- DirectorObservation
- Process
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- InputLeaseOwner
- Domain Docs
- workers.rs
- WorldBarrierWorker
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- mpc.rs
- root_cause.rs
- SCurveCameraArbiter
- locomotion_workers_tests.rs
- execute_reload
- minigames.rs
- arbiter_scurve.rs
- capture.rs
- test_sig_scanner.py
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ExportTests
- cs2_export.py
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- OverlayPrototypes.tsx
- entity_dump.py
- tas_arbiter_combat_tests.rs
- ProcessDiscoveryTests
- GuardContext
- plan_mpc
- PxPerRadCalibrator
- matrix_from_yaw_pitch
- LoadoutPolicyDto
- ReplaySession
- audit_route_3d

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 105 edges
2. `DecisionFrame` - 49 edges
3. `LocomotionCtx` - 47 edges
4. `TasWorldRef` - 46 edges
5. `TasAction` - 45 edges
6. `AgentState` - 43 edges
7. `DynamicObstacle` - 41 edges
8. `TasPlanner` - 40 edges
9. `plan_mpc()` - 40 edges
10. `SensedEntity` - 37 edges

## Surprising Connections (you probably didn't know these)
- `extract_grineer_observation()` --calls--> `angular_diff_rad()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9()` --calls--> `angular_diff_rad()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9()` --calls--> `solve_grineer_step()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `rotate_hex_mask_cw()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `solve_corpus_board()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs

## Import Cycles
- None detected.

## Communities (116 total, 12 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "air_field.rs"
Cohesion: 0.08
Nodes (19): dot3(), dynamic_edge_penalty(), LandscapeGuidance, NavigationCorridor, normalize3(), Option, Self, Vec (+11 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.11
Nodes (41): execute_raycast(), run_elapsed(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse (+33 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "Geometry"
Cohesion: 0.06
Nodes (66): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall(), xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray() (+58 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (28): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts(), FrameAbilityToggles (+20 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.12
Nodes (12): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+4 more)

### Community 8 - "Shared"
Cohesion: 0.17
Nodes (25): global_input_lease(), Mutex, build_objects(), build_route(), build_state(), build_world(), execute_input(), execute_input_leased() (+17 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.10
Nodes (47): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+39 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.18
Nodes (11): back_flip_requires_ten_ticks_while_forward_jump_confirms_in_three(), HudWaypointConfig, HudWaypointStabilizer, is_reversed(), portal_passthrough_caches_projection_across_approach(), portal_passthrough_does_not_project_across_vertical_floors(), PortalPassthrough, Default (+3 more)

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
Cohesion: 0.05
Nodes (66): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+58 more)

### Community 18 - "ReplayStore"
Cohesion: 0.25
Nodes (6): ReplayEntry, replays_root(), ReplayStore, Into, PathBuf, Self

### Community 20 - "engine.rs"
Cohesion: 0.06
Nodes (68): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), apply_guard_action_policy(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), collect_dynamic_targets(), current_or_last_replay_id() (+60 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.20
Nodes (18): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+10 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.07
Nodes (88): add3(), append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets() (+80 more)

### Community 24 - "ReplayApp"
Cohesion: 0.13
Nodes (19): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+11 more)

### Community 25 - "DynamicObstacle"
Cohesion: 0.07
Nodes (71): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), inspect_recent_traps(), load_wfs3(), pure_warframe_r45_ukko_suite(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf (+63 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.21
Nodes (10): cli_arg_value(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result, Self (+2 more)

### Community 27 - "DecisionFrame"
Cohesion: 0.32
Nodes (15): DecisionFrame, dir_size_bytes(), extract_events(), load_frames_only(), load_incidents(), load_incidents_and_merge_timeline_preserve_chronological_order(), LoadedReplay, merge_timeline_and_incidents() (+7 more)

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (44): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+36 more)

### Community 29 - "escape.rs"
Cohesion: 0.10
Nodes (26): airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint(), doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject (+18 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (32): TabDef, TABS, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon(), IconProps, PauseIcon() (+24 more)

### Community 31 - "TasPlanner"
Cohesion: 0.09
Nodes (35): air_field_does_not_thrash_near_local_goal(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), CommitmentState, ControlDirective, CorridorRebuildReason, dist_to_polyline(), distant_moving_target_does_not_thrash_air_field_or_commitment(), dynamics_signature() (+27 more)

### Community 32 - "replay.rs"
Cohesion: 0.12
Nodes (35): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+27 more)

### Community 33 - "dev_api.rs"
Cohesion: 0.15
Nodes (26): apply_ctrl(), apply_tune_patch(), build_trace_events(), build_trace_report(), build_trace_summary(), build_tune_map(), configured_port(), execute_run() (+18 more)

### Community 34 - "TasAction"
Cohesion: 0.14
Nodes (14): commitment_duration_s(), is_grounded_barrier_move(), generate(), Vec, generate(), Vec, PlanContext, Option (+6 more)

### Community 35 - "world_shims.rs"
Cohesion: 0.29
Nodes (7): blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (82): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+74 more)

### Community 40 - "GuardTier"
Cohesion: 0.33
Nodes (3): constraints_across_tiers_merge_strictest_flags(), StubGuard, GuardTier

### Community 41 - "generate_for_medium"
Cohesion: 0.17
Nodes (21): allows_operator_profile(), approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked(), default_parkour_reachability(), detect_medium(), generate_for_medium(), generate_for_medium_with_reachability(), LocomotionMedium, operator_slings_along_l_corridor_and_air_skips_head_on_wall_hop() (+13 more)

### Community 42 - ".default"
Cohesion: 0.19
Nodes (14): BufWriter, append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_targets_delta_roundtrip_and_clear(), load_rejects_legacy_single_wfscene_file_and_supports_seek_and_events_in_wfs3_run(), read_frames_stream_recovers_legacy_stuck_route_versions() (+6 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (26): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+18 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 46 - "replay_cmd.rs"
Cohesion: 0.21
Nodes (21): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+13 more)

### Community 47 - "abilities.rs"
Cohesion: 0.07
Nodes (12): AbilityBuildParams, DesyncCorrection, DesyncObserver, find_wormhole_target(), AirField, Default, Option, Self (+4 more)

### Community 48 - "ReachabilityTable"
Cohesion: 0.09
Nodes (24): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+16 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.12
Nodes (21): clear_los_range_m(), step_archwing_6dof(), step_kdrive_turn(), Option, step_tailwind_dash(), chasm_penalty(), gauss_needs_pre_turn_cancel(), plan_mpc_with_reachability() (+13 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (33): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+25 more)

### Community 51 - "tas_arbiter.rs"
Cohesion: 0.14
Nodes (21): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, base_tick(), calm_move_dir(), camera_basis_from_matrix() (+13 more)

### Community 54 - "LocomotionStateDto"
Cohesion: 0.50
Nodes (4): LocomotionStateDto, FrameKind, LocomotionPolicy, VehicleKind

### Community 55 - "movement_diagnosis.rs"
Cohesion: 0.25
Nodes (16): build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger(), diag_3_wedged_under_1_1m_overhang_escapes() (+8 more)

### Community 56 - "safety.rs"
Cohesion: 0.15
Nodes (4): AttachGuard, DesyncGuard, DownedGuard, FocusGuard

### Community 58 - "LocomotionCtx"
Cohesion: 0.03
Nodes (42): ArchwingWorker, Option, Vec, SharkwingWorker, Option, AbilityHotkey, LocomotionCtx, LocomotionWorker (+34 more)

### Community 60 - "App.tsx"
Cohesion: 0.19
Nodes (27): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+19 more)

### Community 61 - "GuardVerdict"
Cohesion: 0.19
Nodes (6): PreAlignGuard, Default, Self, StuckGuard, GuardVerdict, String

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.11
Nodes (15): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences (+7 more)

### Community 64 - "Warframe Tools"
Cohesion: 0.25
Nodes (7): 1. Модель мира и геометрия, 2. Навигация и поиск пути, 3. Архитектура воркеров и оркестрация, 4. Движение, физика и управление, 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, Warframe Tools

### Community 65 - "SensedEntity"
Cohesion: 0.12
Nodes (28): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+20 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "GuardWorker"
Cohesion: 0.22
Nodes (5): GuardWorker, Send, Sync, BallisticArcGuard, RespawnPitGuard

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "WorkerId"
Cohesion: 0.22
Nodes (9): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, TransitionPhase (+1 more)

### Community 78 - "eelog.rs"
Cohesion: 0.06
Nodes (37): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+29 more)

### Community 81 - "DirectorObservation"
Cohesion: 0.13
Nodes (22): CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom(), MissionDirector (+14 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.08
Nodes (24): focus_guard_immediately_aborts_highest_other_owner(), InputBackend, InputLeaseManager, InputLeaseManager<B>, InputLeaseManager<Win32InputBackend>, key_to_scancode(), KeyIn, MockBackend (+16 more)

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.19
Nodes (7): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker

### Community 90 - "launcher_worker.rs"
Cohesion: 0.17
Nodes (12): classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result, String (+4 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.15
Nodes (7): bounty_tier_slot_norm(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.13
Nodes (35): RgbaFrame, box_at(), resolve_endless_vote_buttons(), analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance() (+27 more)

### Community 93 - "mpc.rs"
Cohesion: 0.08
Nodes (23): profile_label(), action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, clamped_action_dt(), fly_through_doorway_prefers_bullet_jump_while_interact_stop_brakes(), interact_penalty() (+15 more)

### Community 94 - "root_cause.rs"
Cohesion: 0.22
Nodes (10): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+2 more)

### Community 95 - "SCurveCameraArbiter"
Cohesion: 0.18
Nodes (3): Default, SCurveCameraArbiter, SCurveConfig

### Community 96 - "locomotion_workers_tests.rs"
Cohesion: 0.31
Nodes (12): archwing_and_sharkwing_6dof_workers_contract(), base_indoor_ctx(), base_landscape_ctx(), coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources(), coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing(), gauss_modifier_holds_key_1_and_cancels_before_sharp_turn(), kdrive_worker_turns_jumps_and_dismounts_near_cave(), operator_worker_contract_entry_exit_and_void_sling() (+4 more)

### Community 98 - "execute_reload"
Cohesion: 0.67
Nodes (3): execute_reload(), ReloadRequest, ReloadResponse

### Community 99 - "minigames.rs"
Cohesion: 0.06
Nodes (54): angular_diff_rad(), CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker (+46 more)

### Community 100 - "arbiter_scurve.rs"
Cohesion: 0.12
Nodes (16): CursorModeStepOutput, dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), pose_basis_from_matrix(), PreAlignDecision, PreAlignGate, PreAlignState (+8 more)

### Community 105 - "capture.rs"
Cohesion: 0.10
Nodes (20): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), gdi_capture_count(), MemDcGuard (+12 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 110 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 114 - "OverlayPrototypes.tsx"
Cohesion: 0.21
Nodes (11): ProtoState, PROTOTYPE_VARIANTS, useProtoState(), VariantA(), VariantB(), VariantC(), isEditableTarget(), PrototypeSwitcher() (+3 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.24
Nodes (12): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), exterminate_objective_npc_uses_sustained_360_priority_tracking_and_fires(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation() (+4 more)

### Community 120 - "GuardContext"
Cohesion: 0.21
Nodes (8): RespawnPit, GuardContext, GuardOrchestrator, Box, Default, Option, Self, Vec

### Community 121 - "plan_mpc"
Cohesion: 0.05
Nodes (45): plan_mpc(), bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec (+37 more)

### Community 123 - "matrix_from_yaw_pitch"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 124 - "LoadoutPolicyDto"
Cohesion: 0.22
Nodes (7): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams, WalkCounters

### Community 128 - "ReplaySession"
Cohesion: 0.27
Nodes (3): FinishContext, ReplaySession, Option

### Community 131 - "audit_route_3d"
Cohesion: 0.50
Nodes (4): audit_route_3d(), pt_aabb_dist(), Option, RouteAuditDto

## Knowledge Gaps
- **158 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+153 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **12 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `air_field.rs`, `plan_mpc`, `audit_route_3d`, `generate_for_medium`, `geometry_audit.rs`, `HudWaypointStabilizer`, `TasWorldRef`, `landscape/mod.rs`, `mpc.rs`, `movement_diagnosis.rs`, `tas_combat.rs`, `replay_3d.rs`, `DynamicObstacle`, `escape.rs`?**
  _High betweenness centrality (0.104) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `DecisionFrame` to `replay.rs`, `ReplaySession`, `geometry_audit.rs`, `WorkerId`, `.default`, `replay_inspector.rs`, `replay_cmd.rs`, `wf_mem/src/hud_waypoint.rs`, `engine.rs`, `InputLeaseOwner`, `replay_3d.rs`, `DynamicObstacle`, `AsyncReplayWriter`, `root_cause.rs`, `TasPlanner`?**
  _High betweenness centrality (0.066) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `replay.rs`, `air_field.rs`, `level_render.rs`, `audit_route_3d`, `Geometry`, `geometry_audit.rs`, `TasWorldRef`, `engine.rs`, `replay_3d.rs`, `DecisionFrame`, `AsyncReplayWriter`, `TasPlanner`?**
  _High betweenness centrality (0.063) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _158 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `air_field.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08333333333333333 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
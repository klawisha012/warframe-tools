# Graph Report - warframe-tools  (2026-12-03)

## Corpus Check
- 137 files · ~247,090 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2998 nodes · 8015 edges · 121 communities (107 shown, 14 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 257 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `413723db`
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
- replay.rs
- reader.rs
- geometry_audit.rs
- KeySequencer
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- contracts.rs
- SCurveCameraArbiter
- Rust overlay
- engine.rs
- AbilityHotkey
- tas_combat.rs
- replay_3d.rs
- String
- replay_cmd.rs
- warframe-tas/src/main.rs
- plan_mpc
- AsyncReplayWriter
- escape.rs
- ReplaySender
- CapabilitySnapshot
- dev_api.rs
- global_input_lease
- capability_model_tests.rs
- TitaniaWorker
- vitals.rs
- devDependencies
- live.rs
- SceneDump
- director/mod.rs
- DirectorConfig
- modal_worker.rs
- compilerOptions
- replay_inspector.rs
- TasPlanner
- abilities.rs
- Option
- TasWorldRef
- landscape/mod.rs
- tas_arbiter.rs
- plan_local_3d
- tas_core_tests.rs
- ReplaySession
- movement_diagnosis.rs
- GuardWorker
- FakeMem
- LocomotionCtx
- State
- Object
- PreAlignGuard
- tauri.conf.json
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- Warframe Tools
- SensedEntity
- permissions
- ReplayStore
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- WorkerId
- PxPerRadCalibrator
- WorkerAction
- eelog.rs
- triage-labels.md
- guards/mod.rs
- WukongWorker
- Process
- GuardContext
- InputLeaseOwner
- Domain Docs
- workers.rs
- WorldBarrierWorker
- PhysicsModel
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- TasAction
- root_cause.rs
- OperatorWorker
- locomotion_workers_tests.rs
- MissionDirector
- KDriveWorker
- minigames.rs
- arbiter_scurve.rs
- tas_abilities_tests.rs
- capability_reader.rs
- capture.rs
- VoltWorker
- WalkCounters
- test_sig_scanner.py
- tas_arbiter_combat_tests.rs
- build_trace_events
- ExportTests
- cs2_export.py
- NovaWorker
- DirectorObservation
- entity_dump.py
- matrix_from_yaw_pitch
- AgentState
- ProcessDiscoveryTests
- GuardOrchestrator

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 94 edges
2. `plan_mpc()` - 49 edges
3. `DecisionFrame` - 49 edges
4. `LocomotionCtx` - 47 edges
5. `TasWorldRef` - 44 edges
6. `TasAction` - 42 edges
7. `AgentState` - 41 edges
8. `TasPlanner` - 39 edges
9. `SensedEntity` - 37 edges
10. `WorkerId` - 34 edges

## Surprising Connections (you probably didn't know these)
- `extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9()` --calls--> `solve_grineer_step()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `rotate_hex_mask_cw()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `solve_corpus_board()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `load_wfs3()` --calls--> `replays_root()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_offline_bench.rs → crates/wf_replay/src/replay.rs
- `load_wfs3()` --calls--> `world_file_name()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_offline_bench.rs → crates/wf_replay/src/replay.rs

## Import Cycles
- None detected.

## Communities (121 total, 14 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (40): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+32 more)

### Community 1 - "MovementProfile"
Cohesion: 0.08
Nodes (17): profile_label(), dot3(), dynamic_edge_penalty(), LandscapeGuidance, NavigationCorridor, normalize3(), Option, Self (+9 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.09
Nodes (49): execute_raycast(), execute_reload(), BallisticProfileDto, CameraArbiterDto, cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), CtrlRequest, default_layer(), DumpRequest (+41 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "Geometry"
Cohesion: 0.06
Nodes (74): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall(), Item, blocks_view(), foreground_pid(), game_focused(), key_name() (+66 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (45): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchState(), normalizeStateResponse(), POLL_INTERVAL_MS, postCtrl(), postTune(), App() (+37 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.12
Nodes (12): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+4 more)

### Community 8 - "replay.rs"
Cohesion: 0.12
Nodes (36): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), BatchReport, current_git_rev(), d3_pos() (+28 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (72): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+64 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.10
Nodes (47): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+39 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.18
Nodes (11): back_flip_requires_ten_ticks_while_forward_jump_confirms_in_three(), HudWaypointConfig, HudWaypointStabilizer, is_reversed(), portal_passthrough_caches_projection_across_approach(), portal_passthrough_does_not_project_across_vertical_floors(), PortalPassthrough, Default (+3 more)

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (33): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+25 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "contracts.rs"
Cohesion: 0.11
Nodes (17): FrameAbilityToggles, FrameKind, FrameSourceMode, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames() (+9 more)

### Community 18 - "SCurveCameraArbiter"
Cohesion: 0.18
Nodes (3): Default, SCurveCameraArbiter, SCurveConfig

### Community 20 - "engine.rs"
Cohesion: 0.06
Nodes (63): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), apply_guard_action_policy(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_dynamic_targets(), current_or_last_replay_id(), default_director_cfg() (+55 more)

### Community 21 - "AbilityHotkey"
Cohesion: 0.12
Nodes (6): Option, AbilityHotkey, Option, ParkourWorker, Option, Vec

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.05
Nodes (106): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+98 more)

### Community 24 - "String"
Cohesion: 0.16
Nodes (26): BufWriter, analyze_replay_dir(), analyze_replay_dir_with_geometry(), append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint() (+18 more)

### Community 25 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (22): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+14 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.21
Nodes (10): cli_arg_value(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result, Self (+2 more)

### Community 27 - "plan_mpc"
Cohesion: 0.09
Nodes (30): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, clamped_action_dt(), dynamic_obstacle_ahead(), interact_penalty(), is_grounded_barrier_move() (+22 more)

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.12
Nodes (24): async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, Box, Drop (+16 more)

### Community 29 - "escape.rs"
Cohesion: 0.09
Nodes (30): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject, LandingTargetKind (+22 more)

### Community 30 - "ReplaySender"
Cohesion: 0.10
Nodes (9): AtomicU32, ReplaySender, Arc, AtomicBool, AtomicU64, Default, SharedCounters, FinishContext (+1 more)

### Community 31 - "CapabilitySnapshot"
Cohesion: 0.28
Nodes (13): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), default_capability_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities() (+5 more)

### Community 32 - "dev_api.rs"
Cohesion: 0.14
Nodes (33): apply_ctrl(), audit_route_3d(), build_objects(), build_route(), build_state(), build_trace_report(), build_trace_summary(), build_world() (+25 more)

### Community 33 - "global_input_lease"
Cohesion: 0.24
Nodes (15): global_input_lease(), Mutex, apply_tune_patch(), build_tune_map(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_ui_ocr() (+7 more)

### Community 34 - "capability_model_tests.rs"
Cohesion: 0.13
Nodes (7): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 35 - "TitaniaWorker"
Cohesion: 0.20
Nodes (3): Option, Vec, TitaniaWorker

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (80): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+72 more)

### Community 40 - "SceneDump"
Cohesion: 0.21
Nodes (15): TraceSample, binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), Fn, Option, Path, Result, Self, String (+7 more)

### Community 41 - "director/mod.rs"
Cohesion: 0.24
Nodes (6): infer_carry_kind(), CarryItemKind, DirectorDecision, ModalAction, PartialEq, TypedMissionFlags

### Community 42 - "DirectorConfig"
Cohesion: 0.26
Nodes (7): chase_atom(), DirectorConfig, hold_atom(), Default, Into, Self, String

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (28): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+20 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 46 - "TasPlanner"
Cohesion: 0.11
Nodes (28): air_field_does_not_thrash_near_local_goal(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), CommitmentState, ControlDirective, CorridorRebuildReason, dist_to_polyline(), distant_moving_target_does_not_thrash_air_field_or_commitment(), dynamics_signature() (+20 more)

### Community 47 - "abilities.rs"
Cohesion: 0.07
Nodes (14): TasConfig, AbilityBuildParams, DesyncCorrection, DesyncObserver, Default, Option, Self, should_cancel_gauss_rush() (+6 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.17
Nodes (14): clear_los_range_m(), step_archwing_6dof(), seg_aabb_hit(), step_tailwind_dash(), step_mpc_branch(), norm2(), norm3(), Default (+6 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (35): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+27 more)

### Community 51 - "tas_arbiter.rs"
Cohesion: 0.14
Nodes (20): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, base_tick(), calm_move_dir(), camera_basis_from_matrix() (+12 more)

### Community 52 - "plan_local_3d"
Cohesion: 0.08
Nodes (48): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), load_wfs3(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf, simulate_segment(), audit_corridor_clips() (+40 more)

### Community 53 - "tas_core_tests.rs"
Cohesion: 0.18
Nodes (15): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_default_disables_operator() (+7 more)

### Community 55 - "movement_diagnosis.rs"
Cohesion: 0.25
Nodes (16): build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger(), diag_3_wedged_under_1_1m_overhang_escapes() (+8 more)

### Community 56 - "GuardWorker"
Cohesion: 0.12
Nodes (11): GuardWorker, Send, Sync, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard (+3 more)

### Community 58 - "LocomotionCtx"
Cohesion: 0.14
Nodes (6): LocomotionCtx, NavDirectionSource, Default, FrameKind, LocomotionPolicy, Self

### Community 59 - "State"
Cohesion: 0.24
Nodes (6): ArchwingWorker, LocomotionWorker, ParkourModifierWorker, Send, Sync, State

### Community 60 - "Object"
Cohesion: 0.19
Nodes (14): obj(), is_selected(), label(), Name, Object, project(), Rarity, Arc (+6 more)

### Community 61 - "PreAlignGuard"
Cohesion: 0.25
Nodes (4): PreAlignGuard, Default, Self, StuckGuard

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.18
Nodes (9): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences (+1 more)

### Community 64 - "Warframe Tools"
Cohesion: 0.25
Nodes (7): 1. Модель мира и геометрия, 2. Навигация и поиск пути, 3. Архитектура воркеров и оркестрация, 4. Движение, физика и управление, 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, Warframe Tools

### Community 65 - "SensedEntity"
Cohesion: 0.14
Nodes (24): is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_objective(), is_elevator_panel() (+16 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "ReplayStore"
Cohesion: 0.24
Nodes (7): dir_size_bytes(), ReplayEntry, replays_root(), ReplayStore, Into, PathBuf, Self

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
Cohesion: 0.17
Nodes (9): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, TransitionPhase (+1 more)

### Community 77 - "WorkerAction"
Cohesion: 0.10
Nodes (10): Vec, SharkwingWorker, GaussWorker, Option, Vec, Option, WorkerAction, Option (+2 more)

### Community 78 - "eelog.rs"
Cohesion: 0.06
Nodes (35): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+27 more)

### Community 81 - "WukongWorker"
Cohesion: 0.20
Nodes (3): Option, Vec, WukongWorker

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "GuardContext"
Cohesion: 0.22
Nodes (5): GuardContext, Default, Option, GuardVerdict, String

### Community 85 - "InputLeaseOwner"
Cohesion: 0.08
Nodes (24): focus_guard_immediately_aborts_highest_other_owner(), InputBackend, InputLeaseManager, InputLeaseManager<B>, InputLeaseManager<Win32InputBackend>, key_to_scancode(), KeyIn, MockBackend (+16 more)

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.17
Nodes (7): RespawnPit, BarrierAction, BarrierEvaluation, Option, Self, Vec, WorldBarrierWorker

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 90 - "launcher_worker.rs"
Cohesion: 0.11
Nodes (24): box_at(), classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result (+16 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.15
Nodes (7): bounty_tier_slot_norm(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.25
Nodes (22): RgbaFrame, analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_corpus_hex_masks_and_solve_across_16x9_and_21x9() (+14 more)

### Community 93 - "TasAction"
Cohesion: 0.10
Nodes (24): find_wormhole_target(), AirField, commitment_duration_s(), generate(), Vec, generate(), Vec, allows_operator_profile() (+16 more)

### Community 94 - "root_cause.rs"
Cohesion: 0.18
Nodes (12): normalize_action_name(), sector_id_for_pos(), aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn (+4 more)

### Community 96 - "locomotion_workers_tests.rs"
Cohesion: 0.31
Nodes (12): archwing_and_sharkwing_6dof_workers_contract(), base_indoor_ctx(), base_landscape_ctx(), coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources(), coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing(), gauss_modifier_holds_key_1_and_cancels_before_sharp_turn(), kdrive_worker_turns_jumps_and_dismounts_near_cave(), operator_worker_contract_entry_exit_and_void_sling() (+4 more)

### Community 97 - "MissionDirector"
Cohesion: 0.25
Nodes (9): collect_combat_candidates(), interact_atom(), MissionDirector, nearest(), RawAtom, F, Option, InteractGate (+1 more)

### Community 98 - "KDriveWorker"
Cohesion: 0.22
Nodes (3): KDriveWorker, Option, Vec

### Community 99 - "minigames.rs"
Cohesion: 0.06
Nodes (52): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+44 more)

### Community 100 - "arbiter_scurve.rs"
Cohesion: 0.12
Nodes (16): CursorModeStepOutput, dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), pose_basis_from_matrix(), PreAlignDecision, PreAlignGate, PreAlignState (+8 more)

### Community 102 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 103 - "capability_reader.rs"
Cohesion: 0.26
Nodes (22): classifies_all_six_warframes_and_generic_fallback(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), detects_carryable_attachment_and_nullifier_bubble_proximity(), dist3(), hierarchy_matches_any() (+14 more)

### Community 105 - "capture.rs"
Cohesion: 0.10
Nodes (20): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), gdi_capture_count(), MemDcGuard (+12 more)

### Community 106 - "VoltWorker"
Cohesion: 0.29
Nodes (3): Option, Vec, VoltWorker

### Community 107 - "WalkCounters"
Cohesion: 0.40
Nodes (3): Self, TuneParams, WalkCounters

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.24
Nodes (12): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), exterminate_objective_npc_uses_sustained_360_priority_tracking_and_fires(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation() (+4 more)

### Community 110 - "build_trace_events"
Cohesion: 0.67
Nodes (3): build_trace_events(), Vec, TraceEvent

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "NovaWorker"
Cohesion: 0.29
Nodes (3): NovaWorker, Option, Vec

### Community 114 - "DirectorObservation"
Cohesion: 0.43
Nodes (6): is_blocking_pressure_plate(), is_destructible_grate(), is_force_hazard(), is_nearby_console_control(), DirectorObservation, Vec

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "matrix_from_yaw_pitch"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 117 - "AgentState"
Cohesion: 0.23
Nodes (5): chasm_penalty(), AgentState, Default, Self, SpeedCalibrator

### Community 120 - "GuardOrchestrator"
Cohesion: 0.46
Nodes (4): GuardOrchestrator, Box, Self, Vec

## Knowledge Gaps
- **111 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+106 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **14 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `dev_api.rs`, `MovementProfile`, `capability_model_tests.rs`, `level_render.rs`, `tas_abilities_tests.rs`, `geometry_audit.rs`, `HudWaypointStabilizer`, `TasWorldRef`, `landscape/mod.rs`, `plan_local_3d`, `movement_diagnosis.rs`, `tas_combat.rs`, `replay_3d.rs`, `plan_mpc`, `escape.rs`?**
  _High betweenness centrality (0.092) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `level_render.rs` to `dev_api.rs`, `MovementProfile`, `Geometry`, `replay.rs`, `SceneDump`, `geometry_audit.rs`, `TasPlanner`, `TasWorldRef`, `engine.rs`, `plan_local_3d`, `replay_3d.rs`, `plan_mpc`?**
  _High betweenness centrality (0.054) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `replay.rs` to `level_render.rs`, `dev_proto.rs`, `SceneDump`, `geometry_audit.rs`, `WorkerId`, `replay_inspector.rs`, `engine.rs`, `InputLeaseOwner`, `ReplaySession`, `replay_3d.rs`, `String`, `replay_cmd.rs`, `root_cause.rs`, `AsyncReplayWriter`, `escape.rs`, `ReplaySender`?**
  _High betweenness centrality (0.051) - this node is a cross-community bridge._
- **Are the 28 inferred relationships involving `plan_mpc()` (e.g. with `.plan_step_dt_inner()` and `clear_los_range_m()`) actually correct?**
  _`plan_mpc()` has 28 INFERRED edges - model-reasoned connections that need verification._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _111 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13487071977638015 - nodes in this community are weakly interconnected._
- **Should `MovementProfile` be split into smaller, more focused modules?**
  _Cohesion score 0.0841813135985199 - nodes in this community are weakly interconnected._
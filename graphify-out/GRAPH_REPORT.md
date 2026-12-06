# Graph Report - warframe-tools  (2026-12-06)

## Corpus Check
- 165 files · ~308,105 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3615 nodes · 9578 edges · 146 communities (136 shown, 10 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 330 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `94ae753c`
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
- .step
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- contracts.rs
- ReplayStore
- Rust overlay
- engine.rs
- OverlaySnapshot
- tas_combat.rs
- replay_3d.rs
- navmesh_worker.rs
- DynamicObstacle
- warframe-tas/src/main.rs
- DetourNavMesh
- AsyncReplayWriter
- escape.rs
- TabViews.tsx
- TasPlanner
- replay.rs
- dev_api.rs
- plan_indoor_navmesh_with_pricer
- world_shims.rs
- vitals.rs
- devDependencies
- live.rs
- GuardTier
- AbilityBuildParams
- .new
- modal_worker.rs
- compilerOptions
- replay_inspector.rs
- replay_cmd.rs
- abilities.rs
- ReachabilityTable
- TasWorldRef
- landscape/mod.rs
- tas_arbiter.rs
- navmesh_overlay.rs
- generate_parkour_links
- LocomotionStateDto
- movement_diagnosis.rs
- safety.rs
- FakeMem
- LocomotionCtx
- IndoorNavMesh
- App.tsx
- PreAlignGuard
- tauri.conf.json
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- Warframe Tools
- SensedEntity
- permissions
- GuardWorker
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- WorkerId
- input_lease.rs
- capability_reader.rs
- eelog.rs
- triage-labels.md
- Option
- DirectorObservation
- Process
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- InputLeaseOwner
- Domain Docs
- GuardVerdict
- WorldBarrierWorker
- wf_recast_shim.cpp
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- TasAction
- root_cause.rs
- SCurveCameraArbiter
- locomotion_workers_tests.rs
- triangulate.rs
- capability_model_tests.rs
- minigames.rs
- arbiter_scurve.rs
- NavigationCorridor
- plan_mpc
- capture.rs
- CapabilitySnapshot
- AbilityHotkey
- test_sig_scanner.py
- .default
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ExportTests
- cs2_export.py
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- OverlayPrototypes.tsx
- entity_dump.py
- tas_arbiter_combat_tests.rs
- PhysicsModel
- navmesh_triangulate_tests.rs
- ProcessDiscoveryTests
- GuardContext
- tas_core_tests.rs
- PxPerRadCalibrator
- .push_tail
- LoadoutPolicyDto
- EscapeSolver
- RcGuard
- ReplaySession
- dispatch_cinematic_skip_key
- .with_backend
- .solve_with_field
- WfQueryFilter
- tas_abilities_tests.rs
- wf_recast_shim.h
- .default
- WfBakeConfig
- reachability_tests.rs
- WfOffMeshLink
- recast_ffi_tests.rs
- WfNavPoly
- types.rs
- DownedGuard
- wf_bake_tile

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 139 edges
2. `DecisionFrame` - 51 edges
3. `TasWorldRef` - 50 edges
4. `LocomotionCtx` - 47 edges
5. `TasAction` - 47 edges
6. `plan_mpc()` - 46 edges
7. `TasPlanner` - 43 edges
8. `AgentState` - 43 edges
9. `DynamicObstacle` - 41 edges
10. `SensedEntity` - 37 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9()` --calls--> `solve_grineer_step()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `rotate_hex_mask_cw()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `solve_corpus_board()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `load_wfs3()` --calls--> `world_file_name()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_navmesh_bench.rs → crates/wf_replay/src/replay.rs

## Import Cycles
- None detected.

## Communities (146 total, 10 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "air_field.rs"
Cohesion: 0.16
Nodes (8): dot3(), dynamic_edge_penalty(), LandscapeGuidance, normalize3(), seg_aabb_hit(), sky_ray_field_enforces_terrain_clearance_floor_over_rising_hill(), sky_ray_field_steers_cleanly_around_cliff_pillar_under_2ms(), SkyRayField

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.10
Nodes (44): execute_raycast(), execute_reload(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse (+36 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "Geometry"
Cohesion: 0.06
Nodes (66): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall(), xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray() (+58 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (29): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts(), FrameAbilityToggles (+21 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.12
Nodes (13): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+5 more)

### Community 8 - "Shared"
Cohesion: 0.18
Nodes (24): global_input_lease(), Mutex, build_objects(), build_route(), build_state(), execute_input(), execute_input_leased(), execute_launch_vision() (+16 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.15
Nodes (36): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+28 more)

### Community 11 - ".step"
Cohesion: 0.23
Nodes (3): compute_ground_wasd(), KeySequencer, Vec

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
Cohesion: 0.12
Nodes (17): FrameAbilityToggles, FrameKind, FrameSourceMode, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames() (+9 more)

### Community 18 - "ReplayStore"
Cohesion: 0.19
Nodes (16): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+8 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (73): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), allow_transference_queue(), apply_guard_action_policy(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), collect_dynamic_targets() (+65 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.20
Nodes (18): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+10 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.05
Nodes (107): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+99 more)

### Community 24 - "navmesh_worker.rs"
Cohesion: 0.05
Nodes (61): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+53 more)

### Community 25 - "DynamicObstacle"
Cohesion: 0.06
Nodes (82): bench_indoor_navmesh_candidate(), bench_local_3d_baseline(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+74 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.21
Nodes (10): cli_arg_value(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result, Self (+2 more)

### Community 27 - "DetourNavMesh"
Cohesion: 0.09
Nodes (21): c_void, bake_tile(), DetourNavMesh, link_cost_trampoline(), RawTileData, Drop, LinkCostFn, Mutex (+13 more)

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (46): AtomicU32, TraceSample, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+38 more)

### Community 29 - "escape.rs"
Cohesion: 0.32
Nodes (14): airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint(), doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject, narrow_open_top_pit_escapes_via_steep_bullet_jump(), operator_profile_evaluates_void_sling_42_and_rejects_it_under_overhang(), quad_xz() (+6 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (33): ControlPanel(), TabDef, TABS, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon(), IconProps (+25 more)

### Community 31 - "TasPlanner"
Cohesion: 0.09
Nodes (35): air_field_does_not_thrash_near_local_goal(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), CommitmentState, ControlDirective, CorridorRebuildReason, dist_to_polyline(), distant_moving_target_does_not_thrash_air_field_or_commitment(), dynamics_signature() (+27 more)

### Community 32 - "replay.rs"
Cohesion: 0.12
Nodes (45): aggregate_batch(), analyze_frames(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport, current_git_rev() (+37 more)

### Community 33 - "dev_api.rs"
Cohesion: 0.12
Nodes (30): apply_ctrl(), apply_tune_patch(), audit_route_3d(), build_trace_events(), build_trace_report(), build_trace_summary(), build_tune_map(), build_world() (+22 more)

### Community 34 - "plan_indoor_navmesh_with_pricer"
Cohesion: 0.11
Nodes (26): center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh(), plan_indoor_navmesh_with_pricer(), B, Option, Vec, shortcut_flight_3d() (+18 more)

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
Nodes (83): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+75 more)

### Community 40 - "GuardTier"
Cohesion: 0.29
Nodes (3): CinematicGuard, StubGuard, GuardTier

### Community 41 - "AbilityBuildParams"
Cohesion: 0.08
Nodes (35): AbilityBuildParams, Default, Self, generate(), Vec, generate(), Vec, allows_operator_profile() (+27 more)

### Community 42 - ".new"
Cohesion: 0.15
Nodes (19): BufWriter, analyze_frames_detects_stall_hotspot_excluding_kneel(), append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint(), dynamic_obstacles_fingerprint() (+11 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (27): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+19 more)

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
Cohesion: 0.08
Nodes (8): DesyncCorrection, DesyncObserver, Option, should_cancel_gauss_rush(), wrap_pi(), GaussWorker, Option, Vec

### Community 48 - "ReachabilityTable"
Cohesion: 0.20
Nodes (11): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+3 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.10
Nodes (19): clear_los_range_m(), find_wormhole_target(), AirField, step_archwing_6dof(), step_kdrive_turn(), step_tailwind_dash(), chasm_penalty(), step_mpc_branch() (+11 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (36): should_use_sky_field(), AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack (+28 more)

### Community 51 - "tas_arbiter.rs"
Cohesion: 0.20
Nodes (16): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix(), CameraBasis (+8 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (23): above_cut(), append_ab_route_geometry(), append_parabolic_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings, NavMeshOverlayState (+15 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.15
Nodes (28): aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial(), price_parkour_link() (+20 more)

### Community 54 - "LocomotionStateDto"
Cohesion: 0.50
Nodes (4): LocomotionStateDto, FrameKind, LocomotionPolicy, VehicleKind

### Community 55 - "movement_diagnosis.rs"
Cohesion: 0.15
Nodes (22): matrix_from_yaw_pitch(), build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger() (+14 more)

### Community 56 - "safety.rs"
Cohesion: 0.15
Nodes (4): AttachGuard, DesyncGuard, FocusGuard, NullifierGuard

### Community 58 - "LocomotionCtx"
Cohesion: 0.03
Nodes (35): ArchwingWorker, Vec, SharkwingWorker, LocomotionCtx, LocomotionWorker, NavDirectionSource, ParkourModifierWorker, Default (+27 more)

### Community 59 - "IndoorNavMesh"
Cohesion: 0.11
Nodes (15): IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, RwLock, Self, Vec (+7 more)

### Community 60 - "App.tsx"
Cohesion: 0.21
Nodes (25): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+17 more)

### Community 61 - "PreAlignGuard"
Cohesion: 0.21
Nodes (4): PreAlignGuard, Default, Self, StuckGuard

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
Cohesion: 0.11
Nodes (30): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+22 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "GuardWorker"
Cohesion: 0.18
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
Cohesion: 0.17
Nodes (9): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, TransitionPhase (+1 more)

### Community 76 - "input_lease.rs"
Cohesion: 0.11
Nodes (13): InputBackend, InputLeaseManager, key_to_scancode(), KeyIn, MockBackend, MockEvent, MouseIn, RawIn (+5 more)

### Community 77 - "capability_reader.rs"
Cohesion: 0.26
Nodes (22): classifies_all_six_warframes_and_generic_fallback(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), detects_carryable_attachment_and_nullifier_bubble_proximity(), dist3(), hierarchy_matches_any() (+14 more)

### Community 78 - "eelog.rs"
Cohesion: 0.14
Nodes (22): EeLogEvent, EeLogParser, EeLogState, finish_since(), intro_cinematic_retries_skip_with_space_until_stop_or_control_ready(), latest_state(), MissionOutcome, parse_u32_after_ci() (+14 more)

### Community 81 - "DirectorObservation"
Cohesion: 0.16
Nodes (19): chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom(), MissionDirector, ModalAction (+11 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.23
Nodes (4): InputLeaseManager<B>, Duration, Instant, InputLeaseOwner

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 87 - "GuardVerdict"
Cohesion: 0.22
Nodes (4): GuardOverrideAction, GuardVerdict, String, HashSet

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.16
Nodes (8): RespawnPit, BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.15
Nodes (20): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+12 more)

### Community 90 - "launcher_worker.rs"
Cohesion: 0.11
Nodes (24): box_at(), classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result (+16 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.15
Nodes (7): bounty_tier_slot_norm(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.22
Nodes (22): RgbaFrame, analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_corpus_hex_masks_and_solve_across_16x9_and_21x9() (+14 more)

### Community 93 - "TasAction"
Cohesion: 0.08
Nodes (33): commitment_duration_s(), action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, clamped_action_dt(), dynamic_obstacle_ahead(), gauss_needs_pre_turn_cancel() (+25 more)

### Community 94 - "root_cause.rs"
Cohesion: 0.22
Nodes (10): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+2 more)

### Community 95 - "SCurveCameraArbiter"
Cohesion: 0.16
Nodes (5): CursorModeStepOutput, Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 96 - "locomotion_workers_tests.rs"
Cohesion: 0.31
Nodes (12): archwing_and_sharkwing_6dof_workers_contract(), base_indoor_ctx(), base_landscape_ctx(), coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources(), coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing(), gauss_modifier_holds_key_1_and_cancels_before_sharp_turn(), kdrive_worker_turns_jumps_and_dismounts_near_cave(), operator_worker_contract_entry_exit_and_void_sling() (+4 more)

### Community 97 - "triangulate.rs"
Cohesion: 0.44
Nodes (20): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_sphere(), cross(), dot() (+12 more)

### Community 98 - "capability_model_tests.rs"
Cohesion: 0.12
Nodes (8): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 99 - "minigames.rs"
Cohesion: 0.06
Nodes (53): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+45 more)

### Community 100 - "arbiter_scurve.rs"
Cohesion: 0.13
Nodes (14): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), pose_basis_from_matrix(), PreAlignDecision, PreAlignGate, PreAlignState, Option (+6 more)

### Community 102 - "NavigationCorridor"
Cohesion: 0.21
Nodes (5): NavigationCorridor, Option, Self, Vec, segment_travel_time_s()

### Community 103 - "plan_mpc"
Cohesion: 0.21
Nodes (14): plan_mpc(), adaptive_tapered_beam_expands_to_depth_3_on_elevated_balcony_with_railing(), adaptive_tapered_beam_soft_budget_zero_only_aborts_d2_and_preserves_depth_2(), adaptive_tapered_beam_stays_at_depth_2_on_flat_hallway(), adaptive_tapered_beam_triggers_on_chasm_and_setup_actions(), extraction_curb_with_back_wall_high_speed_scale_must_not_retreat_or_reject_escape(), plan_mpc_approaches_downed_interact_stop_directly_without_orbiting(), plan_mpc_does_not_suppress_parkour_impulses_before_door_leaf() (+6 more)

### Community 105 - "capture.rs"
Cohesion: 0.10
Nodes (20): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), gdi_capture_count(), MemDcGuard (+12 more)

### Community 106 - "CapabilitySnapshot"
Cohesion: 0.21
Nodes (14): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), default_capability_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities() (+6 more)

### Community 107 - "AbilityHotkey"
Cohesion: 0.14
Nodes (7): Option, AbilityHotkey, Option, Option, Option, Option, Option

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - ".default"
Cohesion: 0.25
Nodes (9): allow_operator_defaults_false_and_toggles(), base_tick(), disallow_operator_blocks_scan_5_in_apply_transition_gate(), disallow_operator_blocks_scan_5_on_combat_need_warframe_weapons(), disallow_operator_blocks_scan_5_on_interact_gates_and_taps_x_when_grounded(), disallow_operator_blocks_scan_5_on_transference_toggle_action(), hold_ability_scan_keeps_gauss_mach_rush_held_and_releases_on_clear_or_gate(), Self (+1 more)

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

### Community 117 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 118 - "navmesh_triangulate_tests.rs"
Cohesion: 0.35
Nodes (13): assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform(), quat_y(), rotated_convex_walls_preserve_doorway_and_outward_winding() (+5 more)

### Community 120 - "GuardContext"
Cohesion: 0.29
Nodes (7): GuardContext, GuardOrchestrator, Box, Default, Option, Self, Vec

### Community 121 - "tas_core_tests.rs"
Cohesion: 0.17
Nodes (16): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), door_leaves_and_pillars_respect_dynamic_edge_penalties(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator() (+8 more)

### Community 123 - ".push_tail"
Cohesion: 0.49
Nodes (4): Option, V3, Vec, Wfg2Builder

### Community 124 - "LoadoutPolicyDto"
Cohesion: 0.22
Nodes (7): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams, WalkCounters

### Community 125 - "EscapeSolver"
Cohesion: 0.21
Nodes (7): EscapeManeuverKind, EscapeSolution, EscapeSolver, LandingTargetKind, Default, Vec, triggers_when_net_displacement_under_1_2m_over_1_5s_while_moving()

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - "ReplaySession"
Cohesion: 0.27
Nodes (3): FinishContext, ReplaySession, Option

### Community 129 - "dispatch_cinematic_skip_key"
Cohesion: 0.18
Nodes (6): dispatch_cinematic_skip_key(), RecordingBackend, B, F, Mutex, Vec

### Community 130 - ".with_backend"
Cohesion: 0.31
Nodes (7): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<Win32InputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), B, Default, Self, ttl_expiry_releases_all_and_frees_lease()

### Community 131 - ".solve_with_field"
Cohesion: 0.35
Nodes (9): measure_horizontal_wall_clearance(), measure_trajectory_clearance(), measure_trajectory_wall_clearance(), norm3_or_fwd(), AirField, Option, Result, sweep_escape_segment() (+1 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.27
Nodes (8): WfQueryFilter, m_cb, m_user_data, dtMeshTile, dtPoly, dtPolyRef, dtQueryFilter, WfLinkCostCallback

### Community 134 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.20
Nodes (9): WfBorderEdge, a, b, outward_xz, poly_ref, WfStraightPathStep, is_offmesh_link, link_user_id (+1 more)

### Community 136 - ".default"
Cohesion: 0.25
Nodes (7): door_leaf_and_narrow_doorway_suppress_parkour_impulses_at_d0_and_d1(), fly_through_doorway_prefers_bullet_jump_while_interact_stop_brakes(), Self, suppress_ballistic_impulse_blocks_jumps_during_post_combat_settle(), thin_doorframe_prefers_controlled_sprint_over_bullet_jump(), vertical_balcony_climb_preserved_despite_tight_passage(), wall_margin_penalty_prefers_centered_corridor_over_wall_skimming()

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 138 - "reachability_tests.rs"
Cohesion: 0.32
Nodes (3): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "recast_ffi_tests.rs"
Cohesion: 0.52
Nodes (6): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 141 - "WfNavPoly"
Cohesion: 0.40
Nodes (5): WfNavPoly, area, poly_ref, vert_count, verts

### Community 142 - "types.rs"
Cohesion: 0.70
Nodes (4): BorderEdge, NavMeshDebugSnapshot, NavMeshPoly, Vec

### Community 144 - "wf_bake_tile"
Cohesion: 0.67
Nodes (3): wf_bake_tile(), WfBakeConfig, WfOffMeshLink

## Knowledge Gaps
- **195 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+190 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `air_field.rs`, `.solve_with_field`, `tas_abilities_tests.rs`, `geometry_audit.rs`, `HudWaypointStabilizer`, `tas_combat.rs`, `replay_3d.rs`, `navmesh_worker.rs`, `DynamicObstacle`, `escape.rs`, `dev_api.rs`, `plan_indoor_navmesh_with_pricer`, `AbilityBuildParams`, `TasWorldRef`, `landscape/mod.rs`, `navmesh_overlay.rs`, `generate_parkour_links`, `movement_diagnosis.rs`, `IndoorNavMesh`, `TasAction`, `triangulate.rs`, `capability_model_tests.rs`, `NavigationCorridor`, `navmesh_triangulate_tests.rs`?**
  _High betweenness centrality (0.168) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `replay.rs` to `ReplaySession`, `dev_proto.rs`, `geometry_audit.rs`, `WorkerId`, `.new`, `replay_inspector.rs`, `replay_cmd.rs`, `engine.rs`, `navmesh_overlay.rs`, `InputLeaseOwner`, `replay_3d.rs`, `DynamicObstacle`, `AsyncReplayWriter`, `root_cause.rs`, `TasPlanner`?**
  _High betweenness centrality (0.085) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `replay.rs`, `dev_api.rs`, `air_field.rs`, `level_render.rs`, `Geometry`, `NavigationCorridor`, `geometry_audit.rs`, `.new`, `TasWorldRef`, `engine.rs`, `replay_3d.rs`, `AsyncReplayWriter`, `TasAction`, `TasPlanner`?**
  _High betweenness centrality (0.054) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _195 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13352685050798258 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `dev_proto.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10106382978723404 - nodes in this community are weakly interconnected._
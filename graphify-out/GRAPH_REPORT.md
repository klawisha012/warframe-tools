# Graph Report - warframe-tools  (2026-12-08)

## Corpus Check
- 163 files · ~322,543 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 1 file(s) not represented in the graph (top: .ico 1)

## Summary
- 4821 nodes · 11735 edges · 196 communities (176 shown, 20 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 608 edges (avg confidence: 0.82)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `2b29fc08`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- vertical_recovery.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- replay.rs
- types.ts
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- replay_inspector.rs
- Process
- geometry_audit.rs
- KeySequencer
- minigames.rs
- hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- launcher_worker.rs
- contracts.rs
- ocr_worker.rs
- ffi.rs
- engine.rs
- OverlaySnapshot
- wf_autopilot/src/lib.rs
- sys_proc_linux.rs
- sys_x11_linux.rs
- make_base_input
- warframe-tas/src/main.rs
- session_hazards.rs
- InputRequest
- wf_mem/src/lib.rs
- TabViews.tsx
- Local3DPath
- abilities.rs
- Warframe Tools
- indoor_navmesh_router_tests.rs
- IndoorNavMesh
- vitals.rs
- devDependencies
- wf-dev/src/main.rs
- nav_v2_vertical_recovery_tests.rs
- DynamicObstacle
- uinput_linux.rs
- modal_worker.rs
- compilerOptions
- AgentState
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- Iso
- async_writer.rs
- reader.rs
- WorkerId
- live.rs
- build_static_overlay_buffers
- ReachabilityTable
- UnifiedTasConfig
- arrival.rs
- minigames_tests.rs
- FakeMem
- DirectorObservation
- tick
- App.tsx
- replay_cmd.rs
- tauri.conf.json
- ARCHITECTURE.md
- capability_reader.rs
- SensedEntity
- default.json
- Geometry
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- SCurveCameraArbiter
- nav_v2_executor_tests.rs
- triangulate.rs
- dev_api.rs
- DecisionFrame
- wf-replay/src/main.rs
- EeLogParser
- replay_3d.rs
- director/mod.rs
- Process
- PxPerRadCalibrator
- InputLeaseOwner
- eelog.rs
- Snapshot
- CapabilitySnapshot
- wf_recast_shim.cpp
- build_tune_set_patch
- director_tests.rs
- ui_vision.rs
- navmesh_worker.rs
- pipeline.rs
- physx.rs
- landscape/mod.rs
- PredictiveInputArbiter
- wfs3_navmesh_bench.rs
- capture_screen_region
- format_hud_waypoint
- TasAction
- ocr_worker.py
- start_planner_thread
- capture.rs
- evaluate_live_mission
- Kind
- test_sig_scanner.py
- execute_run
- Rust overlay
- ExportTests
- sense_capabilities_with_suit
- c_ulong
- Навигация и маршрут на миникарте
- entity_dump.py
- wf_spatial/src/physics.rs
- recast_ffi_tests.rs
- root_cause.rs
- ProcessDiscoveryTests
- triage-labels.md
- worker_loop
- GeometrySnap
- ReplaySession
- HudWaypointKind
- nav_v2_world_tests.rs
- WfTilePolyMesh
- reachability_tests.rs
- SCurveCameraArbiter
- String
- Mesh
- WfQueryFilter
- UinputInputBackend
- Issue tracker: GitHub
- wf_recast_shim.h
- SceneDump
- sys_input_linux.rs
- adapters.rs
- world_shims.rs
- prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot
- reachability.rs
- WfSolidBox
- Domain Docs
- runtime/mod.rs
- key_events
- AgentState
- FakeProcess
- MovementProfile
- WfBakeConfig
- ReachCombo
- MissionDirector
- bitblt_rgba
- .read_dynamic_near
- HackOutput
- executor.rs
- Decision
- eval_single
- nav_v2_adapters_tests.rs
- GlRenderer
- capture_area
- TasTelemetry
- ArcSlot<T>
- tas_core_tests.rs
- compare.rs
- .put_u32
- capture_pipe
- PhysicsModel
- start
- Item
- tas_abilities_tests.rs
- RuntimeRvas
- .capsule_sweep
- CollisionDisplay
- UinputDevice
- WfOffMeshLink
- InteractGate
- BitmapGuard
- adapters.rs
- TaskAtomKind
- MemDcGuard
- WindowDcGuard
- draw_dynamic_target_labels
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- build_level_buffers
- InteractiveMarkerKind
- director/mod.rs
- RecordingBackend
- WfCorridorPortal
- SelectedObjGuard
- super
- HackFaction
- HackMode
- cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields
- Scene
- save_default_tas_toml

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 185 edges
2. `DynamicObstacle` - 56 edges
3. `V` - 53 edges
4. `DecisionFrame` - 53 edges
5. `Local3DPath` - 51 edges
6. `ReachabilityTable` - 48 edges
7. `TasAction` - 46 edges
8. `SkillContext` - 44 edges
9. `SkillDirective` - 44 edges
10. `IndoorNavMesh` - 44 edges

## Surprising Connections (you probably didn't know these)
- `Decision` --references--> `LocomotionPolicy`  [INFERRED]
  docs/adr/0028-clean-slate-4-layer-navigation.md → apps/wf-overlay/src/types.ts
- `План внедрения` --references--> `Process`  [INFERRED]
  docs/adr/0029-cross-platform-linux-wayland-kde.md → tools/dumper/wfmem.py
- `1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)` --references--> `LocomotionStateDto`  [INFERRED]
  ARCHITECTURE.md → apps/wf-overlay/src/types.ts
- `4.2. Протяжка через протокол и конфиг (минимальный дифф)` --references--> `OverlaySnapshot`  [INFERRED]
  docs/research/node-variant-vision-overlay.md → apps/wf-overlay/src/types.ts
- `4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4)` --references--> `LocomotionPolicy`  [INFERRED]
  GLOSSARY.md → apps/wf-overlay/src/types.ts

## Import Cycles
- 1-file cycle: `apps/warframe-tas/src/main.rs -> apps/warframe-tas/src/main.rs`
- 2-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/entity_predicates.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/entity_predicates.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_proto/src/contracts.rs -> crates/wf_proto/src/lib.rs -> crates/wf_proto/src/contracts.rs`
- 2-file cycle: `crates/wf_mem/src/lib.rs -> crates/wf_mem/src/sys_proc_linux.rs -> crates/wf_mem/src/lib.rs`
- 2-file cycle: `crates/wf_mem/src/lib.rs -> crates/wf_mem/src/sys_x11_linux.rs -> crates/wf_mem/src/lib.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`
- 2-file cycle: `apps/wf-dev/src/replay_cmd.rs -> apps/wf-dev/src/replay_geo.rs -> apps/wf-dev/src/replay_cmd.rs`
- 2-file cycle: `apps/warframe-tas/src/runtime/input_lease.rs -> apps/warframe-tas/src/runtime/uinput_linux.rs -> apps/warframe-tas/src/runtime/input_lease.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/barriers.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/barriers.rs`
- 2-file cycle: `crates/wf_autopilot/src/abilities.rs -> crates/wf_autopilot/src/physics.rs -> crates/wf_autopilot/src/abilities.rs`
- 2-file cycle: `crates/wf_autopilot/src/guards/mod.rs -> crates/wf_autopilot/src/guards/safety.rs -> crates/wf_autopilot/src/guards/mod.rs`
- 2-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/lib.rs`
- 2-file cycle: `crates/wf_proto/src/lib.rs -> crates/wf_proto/src/workers.rs -> crates/wf_proto/src/lib.rs`
- 2-file cycle: `apps/wf-dev/src/live.rs -> apps/wf-dev/src/main.rs -> apps/wf-dev/src/live.rs`
- 3-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_autopilot/src/director/barriers.rs -> crates/wf_autopilot/src/director/entity_predicates.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/barriers.rs`

## Communities (196 total, 20 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.09
Nodes (49): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+41 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.06
Nodes (49): norm_xz_or(), detect_curb_step(), ActiveClimb, ActiveDrop, ActiveStaticRecovery, CLIMB_APPROACH_TIMEOUT_S, CLIMB_ENGAGE_DIST_M, CLIMB_LAUNCH_PAD_TOL_M (+41 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.06
Nodes (39): BallisticProfileDto, CameraArbiterDto, CtrlRequest, DEFAULT_PORT, DumpRequest, DumpResponse, DynamicObstacleDto, Hotspot (+31 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.10
Nodes (13): apply_overlay_mode(), daemon_port_defaults_and_validates(), DEFAULT_DAEMON_PORT, get_daemon_port(), HUD_SIZE, MAIN_WINDOW_LABEL, MODE_CHANGED_EVENT, ModeChangedPayload (+5 more)

### Community 5 - "replay.rs"
Cohesion: 0.07
Nodes (43): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+35 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (31): normalizeStateResponse(), LocomotionTab(), selectFrameSourceMode(), selectManualFrame(), toggleFrameAbility(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot() (+23 more)

### Community 7 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 8 - "replay_inspector.rs"
Cohesion: 0.15
Nodes (20): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+12 more)

### Community 9 - "Process"
Cohesion: 0.17
Nodes (27): all_types(), build_frame(), build_frame_with(), Capture, capture(), capture_with(), client_rect(), EnumWindows() (+19 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.11
Nodes (33): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), CEILING_RAY_FLOOR_EPS_M, CEILING_RAY_TOP_M (+25 more)

### Community 11 - "KeySequencer"
Cohesion: 0.16
Nodes (5): KeySequencer, .MAX_FRAME_DT_MS, .MAX_PHASE_MS, .MIN_FRAME_DT_MS, .MIN_PHASE_MS

### Community 12 - "minigames.rs"
Cohesion: 0.10
Nodes (34): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), CIPHER_FALLBACK_TIMEOUT_S, CONSOLE_SOLVER_TIMEOUT_S, CORPUS_HEX_PITCH_H, CORPUS_INTERNAL_EDGES, corpus_oob_mask(), CorpusClick, CorpusSolution (+26 more)

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.13
Nodes (24): ACTIVE_FLAG, FLAGS_OFFSET, HudDoorwayWaypoint, IGNORED_MARKER_TYPES, is_valid_waypoint_pos(), latest_hud_waypoint(), latest_hud_waypoint_telemetry(), LIVE_HUD_WAYPOINT (+16 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.08
Nodes (17): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+9 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 16 - "launcher_worker.rs"
Cohesion: 0.08
Nodes (37): classify_post_node_click_retries_rollover_and_picks_mission_variant(), box_at(), classify_post_node_click(), classify_post_node_click_handles_confirm_retry_and_launched(), classify_post_node_click_picks_normal_row_over_fissure_nightmare_kuva_alert_sortie(), CONFIRM_LABELS, COUNTDOWN_LABELS, DEFAULT_MAX_STEPS (+29 more)

### Community 17 - "contracts.rs"
Cohesion: 0.10
Nodes (20): FastPose, FrameAbilityToggles, FrameKind, Gauss, Generic, Nova, Saryn, Titania (+12 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.10
Nodes (15): CREATE_NO_WINDOW, OCR_ENGINE_NAME, OCR_PYTHON, OCR_WORKER_SCRIPT, OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker (+7 more)

### Community 19 - "ffi.rs"
Cohesion: 0.08
Nodes (40): bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData, TilePolyMesh (+32 more)

### Community 20 - "engine.rs"
Cohesion: 0.03
Nodes (23): build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), CLOSE_BLOCK_CLEARANCE_M, collect_combat_candidates(), collect_dynamic_targets(), downed_capture_target_during_interact_objective_suppresses_combat(), ExportWorldJob, HOLDING_ASCEND (+15 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "wf_autopilot/src/lib.rs"
Cohesion: 0.08
Nodes (39): map_weapon_state(), CombatAction, Melee, None, Shoot, CombatCandidate, CombatDirective, CombatEvalInput (+31 more)

### Community 23 - "sys_proc_linux.rs"
Cohesion: 0.12
Nodes (16): ee_log_candidates(), ee_log_derives_from_wine_prefix_and_env_override_wins(), ee_log_path(), ee_log_picks_newest_existing_profile_log(), ee_users_dir(), game_ee_log_path(), GAME_EXE, MapEntry (+8 more)

### Community 24 - "sys_x11_linux.rs"
Cohesion: 0.19
Nodes (18): active_window_id(), active_window_pid(), alive(), Candidate, client_rect(), dead(), desktop_size(), desktop_size_does_not_panic() (+10 more)

### Community 25 - "make_base_input"
Cohesion: 0.24
Nodes (12): PredictiveArbiterInput<'static>, NavV2TickInput, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter(), end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link(), end_to_end_landscape_bridge_routes_open_world_and_triggers_archwing() (+4 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.08
Nodes (20): cli_arg_value(), CloseHandle(), CreateMutexW(), D3DKMTSetProcessSchedulingPriorityClass(), ERROR_ALREADY_EXISTS, GetAsyncKeyState(), GetCurrentProcess(), GetLastError() (+12 more)

### Community 27 - "session_hazards.rs"
Cohesion: 0.06
Nodes (30): DOOR_APPROACH_RANGE_M, DOOR_MATCH_RADIUS_M, DOOR_OPEN_MOVE_M, DOOR_STUCK_TIMEOUT_S, DOOR_TRACK_STALE_S, DoorApproachTrack, HazardDetector, LOCKED_DOOR_TTL_S (+22 more)

### Community 28 - "InputRequest"
Cohesion: 0.40
Nodes (5): InputRequest, Click, Key, Move, Type

### Community 29 - "wf_mem/src/lib.rs"
Cohesion: 0.09
Nodes (27): active_window(), classify_hitproxy_weakpoint_multiplier(), find_game_window(), hitproxy_classifier_filters_generic_and_ranks_weakspots(), is_selected(), label(), LIVE, LIVE_PLAYER (+19 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (37): ControlPanel(), isWeb(), renderActiveTab(), renderPrimaryActions(), showLabels(), FLAT_TABS, NAV_GROUPS, NavGroupDef (+29 more)

### Community 31 - "Local3DPath"
Cohesion: 0.23
Nodes (19): polyline_turn_angle_xz(), angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), DOORWAY_WIDTH_M, first_nonzero_dir_xz(), geom_turn_angle(), initial_corridor_dir_xz() (+11 more)

### Community 32 - "abilities.rs"
Cohesion: 0.13
Nodes (3): step_kdrive_turn(), wrap_pi(), norm2()

### Community 33 - "Warframe Tools"
Cohesion: 0.08
Nodes (28): FrameAbilityToggles, FrameSourceMode, HackMode, LocomotionPolicy, LocomotionStateDto, StateResponse, 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko` (+20 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.10
Nodes (34): guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), audit_corridor_clips(), IndoorCorridorQuery, plan_indoor_corridor(), mark_respawn_pits(), plan_indoor_navmesh(), LinkCostFn (+26 more)

### Community 35 - "IndoorNavMesh"
Cohesion: 0.09
Nodes (12): FUNNEL_MAX_INWARD_PULL_M, FUNNEL_PORTAL_PULL_RATIO, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, LinkMap, PenaltyMap, U32FastHasher (+4 more)

### Community 37 - "vitals.rs"
Cohesion: 0.08
Nodes (38): LIVE_VITALS, LIVE_WEAPON, build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_i32_and_f32_roundtrip_and_reject_bad_shadow(), decode_enc_u16(), decode_enc_u16_matches_live_paris_probe() (+30 more)

### Community 38 - "devDependencies"
Cohesion: 0.07
Nodes (32): dependencies, solid-js@^1.9.5, @tauri-apps/api@^2.5.0, devDependencies, jsdom@^26.1.0, @solidjs/testing-library@^0.8.10, tailwindcss@^4.1.4, @tailwindcss/vite@^4.1.4 (+24 more)

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.18
Nodes (18): build_compare_report(), handle_compare_with_path(), cli_rejects_removed_tiles_map_and_legacy_flags(), compare_and_compare_best_handle_mixed_legacy_and_3d_runs(), DEFAULT_TAS_PORT, director_cli_flags_build_tune_set_patch_and_validate_bounds(), main(), pure_3d_http_commands_route_audit_world_trace_and_bench_work() (+10 more)

### Community 40 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.15
Nodes (23): guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing(), hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route(), hazard_recovery_exits_updraft_column_with_single_lateral_air_roll_and_zero_vertical_oscillation(), hazard_recovery_static_pin_exempts_stop_goal_interact_and_opening_door_under_1_2s() (+15 more)

### Community 41 - "DynamicObstacle"
Cohesion: 0.05
Nodes (41): CorridorRebuildEvent, GoalChanged, HazardIntersected, Initial, OffCorridor, direct_fallback_path(), GOAL_CHANGED_DIST_M, GOAL_ON_CORRIDOR_XZ_M (+33 more)

### Community 42 - "uinput_linux.rs"
Cohesion: 0.08
Nodes (25): ABS_X, ABS_Y, BTN_BACK, BTN_LEFT, BTN_RIGHT, char_key(), DEVICE_NAME, EV_ABS (+17 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.09
Nodes (25): DEFAULT_POLL_HZ, EndlessVoteResolution, evaluate_modal_frame(), FALLBACK_CONTINUE_VH, FALLBACK_EXTRACT_VH, MAX_POLL_HZ, MIN_POLL_HZ, modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle() (+17 more)

### Community 44 - "compilerOptions"
Cohesion: 0.12
Nodes (15): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+7 more)

### Community 45 - "AgentState"
Cohesion: 0.21
Nodes (7): AbilityBuildParams, clear_los_range_m(), step_archwing_6dof(), norm3(), StepResult, TasPhysics, TasWorldRef

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 47 - "Iso"
Cohesion: 0.25
Nodes (18): triangulate_region(), ID, Iso, assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union() (+10 more)

### Community 48 - "async_writer.rs"
Cohesion: 0.05
Nodes (22): async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, DEFAULT_CTRL_CAPACITY, DEFAULT_FRAME_CAPACITY, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+14 more)

### Community 49 - "reader.rs"
Cohesion: 0.05
Nodes (46): ACTIVE_FLAG, AVATAR_TRACKER, AvatarTracker, blocks_movement(), camera_axes(), CAMERA_VTABLE_RVA, categories(), ClientToScreen() (+38 more)

### Community 50 - "WorkerId"
Cohesion: 0.05
Nodes (29): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker, GrineerSolverWorker, NarmerSolverWorker, WorkerId, Archwing (+21 more)

### Community 51 - "live.rs"
Cohesion: 0.30
Nodes (19): abort_to_orbiter(), exec_mission_step(), handle_live_cmd(), is_already_in_mission(), is_mission_loaded_state(), is_orbiter_state(), launch_mission_vision(), launch_steps() (+11 more)

### Community 52 - "build_static_overlay_buffers"
Cohesion: 0.10
Nodes (21): AB_ROUTE_Y_OFFSET, above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, BORDER_Y_OFFSET (+13 more)

### Community 53 - "ReachabilityTable"
Cohesion: 0.05
Nodes (61): pricer_without_wall_hop(), flight_capsule_clear(), lift_floor_waypoint_for_flight(), project_onto_pts(), find_upcoming_parkour_segment(), aerial_caps(), AIRBORNE_LINK_CAP, BorderSample (+53 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.13
Nodes (16): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, Json, Toml, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), LOCOMOTION_KEYS (+8 more)

### Community 55 - "arrival.rs"
Cohesion: 0.05
Nodes (43): AIR_HARD_LANDING_VY_M_S, AIR_HOT_SPEED_M_S, ARRIVAL_ENGAGE_DIST_XZ_M, ARRIVAL_MAX_DY_M, ArrivalDecision, ArrivalInput, ArrivalTargetKind, Console (+35 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.07
Nodes (8): console_hacking_worker_routes_by_faction_and_falls_back_auto_to_cipher_on_solver_failure(), generate_connected_corpus_board(), INTERNAL_EDGES, randomized_50_grineer_wheels_solve_100_percent_with_zero_untoggles(), Rng, wrap_diff(), keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig

### Community 58 - "DirectorObservation"
Cohesion: 0.24
Nodes (9): is_boss_target(), is_destructible_objective(), chase_atom(), DirectorConfig, DirectorObservation, hold_atom(), interact_atom(), nearest() (+1 more)

### Community 59 - "tick"
Cohesion: 0.21
Nodes (10): Shared, capture_visual_static(), finite(), PHYSX_TARGET, publish(), read_visual_static(), refresh_geometry(), sleep_unless() (+2 more)

### Community 60 - "App.tsx"
Cohesion: 0.11
Nodes (38): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+30 more)

### Community 61 - "replay_cmd.rs"
Cohesion: 0.11
Nodes (27): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+19 more)

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.07
Nodes (20): ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences, Considered Options, ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam, Consequences, Considered Options, ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment), Consequences (+12 more)

### Community 64 - "capability_reader.rs"
Cohesion: 0.09
Nodes (19): ARCHWING_MOUNT_RADIUS_M, cap_cell(), CARRYABLE_ATTACH_RADIUS_M, classifies_interactive_markers_and_publishes_global_snapshot(), classify_hack_faction(), dist3(), FRAME_SARYN, InteractiveMarker (+11 more)

### Community 65 - "SensedEntity"
Cohesion: 0.11
Nodes (25): is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_endless_hold_zone(), is_exit_entity(), is_exterminate_zone_or_attack() (+17 more)

### Community 66 - "default.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 67 - "Geometry"
Cohesion: 0.13
Nodes (34): landscape_route_to_corridor(), probe_landscape_ceiling(), probe_landscape_width(), point_in_aabb(), seg_hits_aabb(), SMOOTH_CLEARANCE_MIN_M, build_segment_metadata_cached(), CLEAR_TARGET_M (+26 more)

### Community 68 - "guard_orchestrator_tests.rs"
Cohesion: 0.05
Nodes (27): GuardContext, GuardOrchestrator, .TIER_ORDER, GuardWorker, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard (+19 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.22
Nodes (8): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), read_linked_effect_pos(), _read_u32(), _read_u64(), _read_vec3()

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (7): _longest_anchor(), parse_pattern(), parse_pe_sections(), resolve_rip_rva(), scan_pattern(), scan_rvas(), to_cs2_offsets()

### Community 73 - "SCurveCameraArbiter"
Cohesion: 0.07
Nodes (33): CALIB_SETTLE_MS, IDLE_DEADZONE_RAD, is_impulse_aligned(), LIVE_MAX_PX_PER_RAD, LIVE_MIN_PX_PER_RAD, NOMINAL_CAM_VEL_RAD_S, nonzero_dir3(), PRE_TURN_DEADZONE_RAD (+25 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.16
Nodes (23): CorridorEvent, Clear, Corner, Doorway, LowVent, ParkourEdge, StopGoal, ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf() (+15 more)

### Community 75 - "triangulate.rs"
Cohesion: 0.25
Nodes (30): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+22 more)

### Community 76 - "dev_api.rs"
Cohesion: 0.05
Nodes (53): global_input_lease(), key_to_scancode(), append_ocr_log(), audit_route_3d(), build_objects(), build_route(), build_state(), build_trace_events() (+45 more)

### Community 77 - "DecisionFrame"
Cohesion: 0.13
Nodes (22): add3(), append_player_geometry(), camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), compute_camera_vp(), compute_camera_vp_handles_all_three_modes(), desired_follow_geometry(), dir_from_yaw_pitch(), draw_3d_viewport() (+14 more)

### Community 78 - "wf-replay/src/main.rs"
Cohesion: 0.13
Nodes (7): apply_theme(), inspected_key(), InspectedKey, main(), ReplayApp, sync_layer_visibility(), sync_layer_visibility_syncs_dynamic_obstacles_and_3d()

### Community 79 - "EeLogParser"
Cohesion: 0.13
Nodes (14): EeLogEvent, BountyStageChanged, EndlessRotationPrompt, MissionControlReady, MissionOutcome, WaveOrRoundCompleted, EeLogParser, intro_cinematic_retries_skip_with_space_until_stop_or_control_ready() (+6 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.07
Nodes (51): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets(), append_dynamic_targets_emits_geometry_for_npcs_and_combat_target() (+43 more)

### Community 81 - "director/mod.rs"
Cohesion: 0.23
Nodes (9): BarrierAction, BarrierEvaluation, ElevatorRide, is_blocking_pressure_plate(), is_destructible_grate(), is_elevator_panel(), is_force_hazard(), is_friendship_door() (+1 more)

### Community 82 - "Process"
Cohesion: 0.27
Nodes (4): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process

### Community 83 - "PxPerRadCalibrator"
Cohesion: 0.25
Nodes (6): PxPerRadCalibrator, .MAX_OBS_RAD, .MAX_PX_PER_RAD, .MIN_OBS_RAD, .MIN_PX_PER_RAD, .MIN_SENT_PX

### Community 85 - "InputLeaseOwner"
Cohesion: 0.05
Nodes (30): focus_guard_immediately_aborts_highest_other_owner(), InputBackend, InputLeaseManager<B>, InputLeaseManager<PlatformInputBackend>, KeyIn, MockBackend, MockEvent, CursorPos (+22 more)

### Community 86 - "eelog.rs"
Cohesion: 0.13
Nodes (17): arm(), ARMED_WINDOW, cinematic_skip_routes_through_input_lease_and_respects_priority(), CINEMATIC_SKIP_TTL, dispatch_cinematic_skip_key(), eelog_override_wins_and_fallback_used_only_without_it(), eelog_path(), eelog_reopen_detects_file_replacement_even_when_new_file_is_larger() (+9 more)

### Community 88 - "CapabilitySnapshot"
Cohesion: 0.15
Nodes (14): PolicyAdapterInput<'a>, classifies_all_six_warframes_and_generic_fallback(), default_capability_snapshot(), detects_carryable_attachment_and_nullifier_bubble_proximity(), obj(), sense_capabilities_from_objects(), sense_capabilities_from_snapshot(), senses_archwing_kdrive_and_operator_vehicles() (+6 more)

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.10
Nodes (15): WfNavMesh, WfNavMeshQuery, wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path() (+7 more)

### Community 90 - "build_tune_set_patch"
Cohesion: 0.25
Nodes (10): build_tune_set_patch(), DirectorCliFlags, extract_director_flags(), load_tune_presets_dyn(), parse_bounty_tier_arg(), parse_hack_mode_arg(), parse_rotations_arg(), save_tune_presets_dyn() (+2 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.13
Nodes (14): blocking_orokin_pressure_plate_routes_walk_over_and_cools_down_while_ignoring_side_traps(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), endless_vote_modal_clicks_battle_until_target_rotations_then_extract(), ent(), mid_mission_lotus_capture_to_exterminate_and_lockdown_reset_stop_gates_preserving_session_pits(), mobile_defense_and_carryables_pick_up_datamass_before_console_and_defend(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue() (+6 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.08
Nodes (34): capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), gdi_capture_count(), NormRect, .FULL, RgbaFrame, analyze_modal_frame(), CorpusHexExtraction (+26 more)

### Community 93 - "navmesh_worker.rs"
Cohesion: 0.26
Nodes (10): Focus, IMMEDIATE_PRIORITY_RADIUS_M, NavMeshWorker, pick_next_tile(), player_dist_xz(), PRIORITY_RADIUS_M, SharedState, split_immediate_batch() (+2 more)

### Community 94 - "pipeline.rs"
Cohesion: 0.08
Nodes (12): SCAN_ARCHWING_LAUNCHER, SCAN_KDRIVE_LAUNCHER, CompositeNavV2Extension<'a, 'b>, GRAVITY_M_S2, LANDSCAPE_OFF_CORRIDOR_XZ_M, min_dist_xz_to_polyline(), NavV2Pipeline, NavV2TickOutput (+4 more)

### Community 95 - "physx.rs"
Cohesion: 0.09
Nodes (21): CELL, classify_dynamic_box(), DYN_MIN_EXTENT, DYN_MOVEMENT_BITS, dynamic_obstacle_filter_keeps_void_barriers_and_doors_while_excluding_npcs_and_view_meshes(), FLAG_TRIGGER, is_dynamic_obstacle(), MAX_ACTORS (+13 more)

### Community 96 - "landscape/mod.rs"
Cohesion: 0.06
Nodes (32): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CELL_DEEP_WATER, CELL_HAS_GROUND, CELL_HOLE, CELL_TALL_OBSTACLE, detect_world_topology() (+24 more)

### Community 97 - "PredictiveInputArbiter"
Cohesion: 0.12
Nodes (12): FlatInputOwner, CombatAim, Interact, Locomotion, Minigame, UiModal, PredictiveArbiterInput, PredictiveArbiterOutput (+4 more)

### Community 98 - "wfs3_navmesh_bench.rs"
Cohesion: 0.11
Nodes (13): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+5 more)

### Community 99 - "capture_screen_region"
Cohesion: 0.33
Nodes (3): capture_screen_region(), live_kwin_capture_screen_corner(), rgba_frame_to_rgb_image_preserves_channels()

### Community 100 - "format_hud_waypoint"
Cohesion: 0.16
Nodes (9): format_objects(), format_report(), format_state(), format_trace_samples(), format_world(), print_report(), format_hud_waypoint(), formats_hud_waypoint_telemetry_line() (+1 more)

### Community 101 - "TasAction"
Cohesion: 0.10
Nodes (18): TasAction, AbilityCast, AimGlide, AirRoll, BrakeDoubleJump, BulletJump, DoubleJump, FlightThrust3D (+10 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.12
Nodes (14): _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr(), _probe_active_provider() (+6 more)

### Community 103 - "start_planner_thread"
Cohesion: 0.15
Nodes (14): http_removed_map_and_tiles_return_404_and_pure_3d_endpoints_succeed(), build_nav_v2_replay_records(), directive_slot(), EngineHandles, GetForegroundWindow(), locomotion_toml_save_and_load_roundtrip_preserves_other_keys(), nav_v2_bj_reject(), sector_id_for_pos() (+6 more)

### Community 105 - "capture.rs"
Cohesion: 0.11
Nodes (20): BI_RGB, check_window(), client_size(), collect_warframe_hwnd(), DIB_RGB_COLORS, EnumWindows(), find_warframe_window(), GDI_CAPTURE_CALLS (+12 more)

### Community 106 - "evaluate_live_mission"
Cohesion: 0.12
Nodes (9): configured_port(), ALL_PROFILES, CONFIG, evaluate_live_mission(), LiveMissionEval, PlannerDirective, profile_label(), TasConfig (+1 more)

### Community 107 - "Kind"
Cohesion: 0.18
Nodes (11): info(), Kind, Box, Capsule, Convex, HeightField, Mesh, Plane (+3 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.13
Nodes (8): classes_from_snapshot(), code(), export(), rust_offsets_code(), _build_synthetic_pe(), _pack_rip_disp32(), SigScannerTests, place()

### Community 109 - "execute_run"
Cohesion: 0.08
Nodes (17): apply_ctrl(), build_trace_report(), execute_reload(), execute_run(), clear_trace(), current_or_last_replay_id(), is_active(), parse_profile() (+9 more)

### Community 112 - "sense_capabilities_with_suit"
Cohesion: 0.39
Nodes (11): classify_frame_kind(), classify_interactive_marker(), contains_ci(), hierarchy_matches_any(), is_archwing_entity(), is_capability_or_marker_class(), is_carryable_entity(), is_kdrive_entity() (+3 more)

### Community 113 - "c_ulong"
Cohesion: 0.18
Nodes (10): ioc(), UI_ABS_SETUP, UI_DEV_CREATE, UI_DEV_DESTROY, UI_DEV_SETUP, UI_SET_ABSBIT, UI_SET_EVBIT, UI_SET_KEYBIT (+2 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.23
Nodes (14): _active_rvas(), capture(), find_warframe_pid(), header(), main(), names(), ProcessEntry32W, qword() (+6 more)

### Community 116 - "wf_spatial/src/physics.rs"
Cohesion: 0.11
Nodes (19): AIR, DT, FLAT, Floor, K_1, K_5, K_A, K_CTRL (+11 more)

### Community 117 - "recast_ffi_tests.rs"
Cohesion: 0.29
Nodes (7): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 118 - "root_cause.rs"
Cohesion: 0.11
Nodes (17): normalize_action_name(), aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, AttachGap, CameraInstability (+9 more)

### Community 121 - "worker_loop"
Cohesion: 0.15
Nodes (7): BatchMockDriver, BatchSnapshot, MockDriver, MockSnapshot, TileBakeDriver, worker_loop(), TileCoord

### Community 122 - "GeometrySnap"
Cohesion: 0.13
Nodes (13): geometry_from_shapes_handles_extreme_and_non_finite_bounds(), GeometrySnap, GeomSnap, Box, Capsule, Convex, Height, Mesh (+5 more)

### Community 124 - "HudWaypointKind"
Cohesion: 0.22
Nodes (10): classify_waypoint_kind(), contains_ci(), dist_sq(), extract_hud_waypoint_from_objects(), priority_rank(), HudWaypointKind, Doorway, Extraction (+2 more)

### Community 125 - "nav_v2_world_tests.rs"
Cohesion: 0.09
Nodes (12): TelemetrySanitizer, .MAX_CAM_DT_S, .MAX_LIVE_CLEARANCE_M, .MIN_CAM_DT_S, HazardTickInput, build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong() (+4 more)

### Community 127 - "WfTilePolyMesh"
Cohesion: 0.09
Nodes (17): WfTilePolyMesh, RcGuard, chf, cset, dmesh, pmesh, solid, wf_free_tile_polymesh() (+9 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.12
Nodes (3): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 129 - "SCurveCameraArbiter"
Cohesion: 0.11
Nodes (7): CursorModeStepOutput, DEFAULT_MAX_ACCEL_RAD_S2, DEFAULT_PRE_ALIGN_CONE_RAD, HARD_MAX_ACCEL_RAD_S2, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 130 - "String"
Cohesion: 0.14
Nodes (16): append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_targets_delta_roundtrip_and_clear(), load_rejects_legacy_single_wfscene_file_and_supports_seek_and_events_in_wfs3_run(), now_unix_ms(), read_frames_stream() (+8 more)

### Community 131 - "Mesh"
Cohesion: 0.15
Nodes (11): capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), Geom, Box, Capsule, Convex, Height, Mesh, Sphere (+3 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.12
Nodes (12): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+4 more)

### Community 133 - "UinputInputBackend"
Cohesion: 0.19
Nodes (10): char_events(), cursor_events(), Ev, event_sequences_end_with_one_syn_report(), key_events(), mouse_btn_events(), mouse_move_events(), SYN (+2 more)

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.08
Nodes (22): WfNavMesh, WfNavMeshQuery, WfTilePolyMesh, WfBorderEdge, a, b, outward_xz, poly_ref (+14 more)

### Community 136 - "SceneDump"
Cohesion: 0.13
Nodes (13): binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), SCENE_MAGIC, SceneDump, SceneMeta, SceneMetaOwned, wfs3_loader_rejects_legacy_wfs2_json_and_garbage(), InteractiveBarrier, InteractiveBarrierKind (+5 more)

### Community 137 - "sys_input_linux.rs"
Cohesion: 0.14
Nodes (26): BITMAP_LEN, daemon_hotkeys_and_ioctl_number_match_kernel_headers(), device_bitmap(), device_bitmap_rejects_a_file_that_is_not_an_evdev_node(), DEVICES, evdev_to_vk(), eviocgkey(), generic_modifiers_see_both_sides_and_specific_ones_stay_specific() (+18 more)

### Community 138 - "adapters.rs"
Cohesion: 0.11
Nodes (16): AbilityTrigger, any_frame_ability_allowed(), FlightFollowCorridor, FlightFollowDecision, FlightKind, Archwing, Sharkwing, Titania (+8 more)

### Community 139 - "world_shims.rs"
Cohesion: 0.13
Nodes (14): blocks_view(), COLLISION, DYNAMIC_OBSTACLES, foreground_pid(), game_focused(), GEOM, GetAsyncKeyState(), GetForegroundWindow() (+6 more)

### Community 140 - "prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot"
Cohesion: 0.40
Nodes (8): drop_shuts_down_cleanly_while_idle_and_while_baking(), empty_geom(), indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks(), NavMeshWorker<D>, parallel_batch_driver_publishes_immediate_player_priority_first_then_full_mission_and_links(), prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot(), wait_until(), world_pointer_change_resets_driver_and_rebuilds_without_stale_leak()

### Community 141 - "reachability.rs"
Cohesion: 0.13
Nodes (13): DXZ_COLS, DXZ_MAX, DY_MAX, DY_MIN, DY_ROWS, GRID_STEP, MAX_PITCH_RAD, MAX_STEPS (+5 more)

### Community 142 - "WfSolidBox"
Cohesion: 0.14
Nodes (18): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_polymesh_build_tile_data(), WfSolidBox, aabb_hi, aabb_lo (+10 more)

### Community 143 - "Domain Docs"
Cohesion: 0.40
Nodes (4): Before exploring, read these, Domain Docs, Layout, Vocabulary and ADR alignment

### Community 144 - "runtime/mod.rs"
Cohesion: 0.26
Nodes (7): EeLogState, finish_since(), latest_state(), MissionOutcome, Failed, ready(), state_slot()

### Community 145 - "key_events"
Cohesion: 0.40
Nodes (3): scan_to_evdev(), scan_to_evdev_covers_every_known_key_with_a_distinct_code(), scan_to_evdev_exact_values()

### Community 146 - "AgentState"
Cohesion: 0.09
Nodes (18): DesyncCorrection, ExitFlightForInteract, None, ResetToParkourAir, DesyncObserver, .ENERGY_STALL_MS, .GRAVITY_DESYNC_MS, .GRAVITY_FALL_VY_M_S (+10 more)

### Community 148 - "MovementProfile"
Cohesion: 0.17
Nodes (9): MovementProfile, Flight3D, GaussRush, NovaPortal, OperatorParkour, TitaniaFlight, UniversalParkour, VoltSpeed (+1 more)

### Community 149 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 150 - "ReachCombo"
Cohesion: 0.22
Nodes (12): fill_interior_gaps(), ReachCombo, BjAirRoll, BjDoubleJump, BjDoubleJumpAirRoll, BulletJump, Flight3D, None (+4 more)

### Community 151 - "MissionDirector"
Cohesion: 0.15
Nodes (3): WorldBarrierWorker, MissionDirector, RespawnPit

### Community 152 - "bitblt_rgba"
Cohesion: 0.22
Nodes (9): bgra_to_rgba(), BitBlt(), bitblt_rgba(), BitmapInfoHeader, GetDIBits(), live_kwin_capture_area(), report(), screen_rect() (+1 more)

### Community 153 - ".read_dynamic_near"
Cohesion: 0.32
Nodes (9): actor_array(), actors(), Memory, MeshCache, np_physics(), Rd, Rd<'_, M>, read_actor() (+1 more)

### Community 154 - "HackOutput"
Cohesion: 0.26
Nodes (5): HackController, HackOutput, idle_active_output(), ModalObservation, resolved_cipher_hotkey()

### Community 155 - "executor.rs"
Cohesion: 0.05
Nodes (48): resolve_stop_dist(), AheadWindow, DOORWAY_LINTEL_DEFAULT_H_M, LOOKAHEAD_HORIZON_M, LOW_VENT_CEIL_H_M, STRAIGHT_MIN_CEIL_H_M, STRAIGHT_MIN_WIDTH_M, STRAIGHT_TURN_LIMIT_RAD (+40 more)

### Community 156 - "Decision"
Cohesion: 0.07
Nodes (28): ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton), Consequences, Considered Options, Context, Decision, Критерии проверки каждой фазы, План внедрения, Правила для кода (действуют с Фазы 1) (+20 more)

### Community 157 - "eval_single"
Cohesion: 0.14
Nodes (16): SCAN_A, SCAN_D, SCAN_S, airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), extraction_pad_sweeps_after_3s_motionless_hold() (+8 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.15
Nodes (15): all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight(), kdrive_surface_steering_respects_allow_kdrive_policy_and_hops_small_obstacles(), landscape_sky_and_ground_routes_convert_to_typed_local3d_corridors() (+7 more)

### Community 160 - "capture_area"
Cohesion: 0.28
Nodes (6): capture_area(), capture_body(), capture_reply(), capture_reply_parses_kwin_dictionary_and_rejects_bad_fields(), CaptureBody, CaptureReply

### Community 161 - "TasTelemetry"
Cohesion: 0.09
Nodes (20): ARBITER_TEL, resolve_nav_v2_worker_and_family(), TasTelemetry, update_action_counters(), ArbiterTelemetry, CameraOwner, CombatFreeFrame, Idle (+12 more)

### Community 163 - "tas_core_tests.rs"
Cohesion: 0.16
Nodes (8): SpeedCalibrator, .MAX_SCALE, .MIN_CLEARANCE_M, .MIN_SCALE, .MIN_SINCE_IMPULSE_MS, box_tris(), floor_quad(), physics_never_tunnels_through_thin_wall()

### Community 164 - "compare.rs"
Cohesion: 0.33
Nodes (5): append_run_log(), best_logged_duration(), handle_compare_cmd(), run_elapsed(), runs_log_file()

### Community 165 - ".put_u32"
Cohesion: 0.40
Nodes (9): dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem, hier(), marker_doorway_0x6a8_persists_extraction_and_ignores_new_extraction_head_pos(), missing_or_inactive_markers_return_none(), rejects_nan_infinite_zero_and_out_of_range_coordinates() (+1 more)

### Community 166 - "capture_pipe"
Cohesion: 0.38
Nodes (5): capture_area_wire_format_matches_kwin_signature(), capture_pipe(), drain_pipe(), drain_pipe_cancel_and_closed_pipe_return_without_waiting_for_a_timeout(), drain_pipe_reads_a_frame_larger_than_the_pipe_buffer_before_its_size_is_known()

### Community 167 - "PhysicsModel"
Cohesion: 0.25
Nodes (6): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel

### Community 168 - "start"
Cohesion: 0.28
Nodes (3): EeLogSession, SkipAction, start()

### Community 169 - "Item"
Cohesion: 0.50
Nodes (4): Item, Err, Obj, Skip

### Community 170 - "tas_abilities_tests.rs"
Cohesion: 0.26
Nodes (7): should_cancel_gauss_rush(), box_tris(), corridor_geom(), floor_quad(), titania_razorwing_capsule_and_desync_observer(), volt_speed_gauss_rush_and_open_world_vehicle_kinematics(), wukong_cloud_walker_ghost_flight_and_combat_filtering()

### Community 171 - "RuntimeRvas"
Cohesion: 0.28
Nodes (11): find_pe_section(), refine_vtables_from_memory(), refines_vtables_via_self_handle_cross_ref_when_unmatched(), resolve_rip_rva(), resolve_rvas_from_pe_bytes(), resolve_rvas_from_text(), resolve_rvas_with_mask(), resolves_shifted_rip_relative_signatures_in_text_section() (+3 more)

### Community 172 - ".capsule_sweep"
Cohesion: 0.18
Nodes (20): xform_shape_point(), add(), cell(), conj(), cross(), dot(), inv_dir(), mesh_bvh_finds_the_same_hits_as_brute_force() (+12 more)

### Community 173 - "CollisionDisplay"
Cohesion: 0.50
Nodes (4): CollisionDisplay, Off, Shaded, Wireframe

### Community 174 - "UinputDevice"
Cohesion: 0.38
Nodes (3): ioctl(), ioctl_value(), live_uinput_device_appears()

### Community 175 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 176 - "InteractGate"
Cohesion: 0.29
Nodes (7): InteractGate, CaptureTarget, ConsoleOrElevator, ExitFlightForInteract, HoldPosition, None, ReviveDowned

### Community 177 - "BitmapGuard"
Cohesion: 0.40
Nodes (3): BitmapGuard, CreateCompatibleBitmap(), DeleteObject()

### Community 178 - "adapters.rs"
Cohesion: 0.06
Nodes (28): FLIGHT_BOOST_MIN_CHORD_M, FLIGHT_LOS_SCAN_M, FLIGHT_STANDARD_CAPSULE_R_M, FLIGHT_TITANIA_CAPSULE_R_M, FLIGHT_WALL_REPULSION_CLR_M, GAUSS_RUSH_MIN_STRAIGHT_M, LANDSCAPE_DOORWAY_WIDTH_M, LANDSCAPE_GOAL_REACHED_M (+20 more)

### Community 179 - "TaskAtomKind"
Cohesion: 0.22
Nodes (9): TaskAtomKind, CarryToSocket, ChaseKill, EmergencyUnblock, ExploreBountyStage, Extract, HoldOrClearZone, InteractObjective (+1 more)

### Community 180 - "MemDcGuard"
Cohesion: 0.40
Nodes (3): CreateCompatibleDC(), DeleteDC(), MemDcGuard

### Community 181 - "WindowDcGuard"
Cohesion: 0.40
Nodes (3): GetDC(), ReleaseDC(), WindowDcGuard

### Community 182 - "draw_dynamic_target_labels"
Cohesion: 0.11
Nodes (17): CameraMode, FirstPerson, Follow, FreeFly, draw_3d_hud_overlay(), draw_dynamic_target_labels(), dynamic_target_color(), pick_at_screen_pos_hits_shape_and_misses_empty_space() (+9 more)

### Community 183 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.40
Nodes (5): 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 184 - "build_level_buffers"
Cohesion: 0.33
Nodes (3): static_layer_visible(), layer_visibility_maps_all_five_3d_layers(), LayerVisibility

### Community 185 - "InteractiveMarkerKind"
Cohesion: 0.40
Nodes (5): InteractiveMarkerKind, BountyNpcConversation, CarryablePickup, CipherConsole, ElevatorCallOrSwitch

### Community 186 - "director/mod.rs"
Cohesion: 0.09
Nodes (23): BOUNTY_CONFIRM_NORM, bounty_tier_slot_norm(), CAPTURE_TO_EXTERMINATE_FALLBACK_S, DirectorDecision, HACK_CENTER_NORM, HACK_CIPHER_BTN_NORM, LIFE_SUPPORT_CRITICAL_PCT, ModalAction (+15 more)

### Community 188 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 191 - "HackFaction"
Cohesion: 0.40
Nodes (5): HackFaction, Corpus, Grineer, Narmer, Unknown

### Community 192 - "HackMode"
Cohesion: 0.50
Nodes (4): HackMode, AutoCipherWithFallback, CipherOnly, ManualSolverOnly

### Community 193 - "cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields"
Cohesion: 0.33
Nodes (4): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 195 - "Scene"
Cohesion: 0.50
Nodes (4): Scene, Approach, Extraction, Landing

### Community 198 - "save_default_tas_toml"
Cohesion: 0.32
Nodes (6): apply_tune_patch(), build_tune_map(), load_config_toml(), save_default_tas_toml(), save_locomotion_to_toml(), tas_toml_path()

## Knowledge Gaps
- **393 isolated node(s):** `Current`, `Lower`, `Upper`, `DynamicObstacle`, `HeightField` (+388 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1533 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `Mesh`, `adapters.rs`, `prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot`, `AgentState`, `ffi.rs`, `wf_autopilot/src/lib.rs`, `make_base_input`, `.read_dynamic_near`, `executor.rs`, `eval_single`, `Local3DPath`, `indoor_navmesh_router_tests.rs`, `IndoorNavMesh`, `DynamicObstacle`, `tas_abilities_tests.rs`, `.capsule_sweep`, `AgentState`, `Iso`, `adapters.rs`, `build_static_overlay_buffers`, `ReachabilityTable`, `arrival.rs`, `nav_v2_executor_tests.rs`, `triangulate.rs`, `DecisionFrame`, `replay_3d.rs`, `navmesh_worker.rs`, `pipeline.rs`, `physx.rs`, `landscape/mod.rs`, `wfs3_navmesh_bench.rs`, `Kind`, `worker_loop`, `GeometrySnap`, `nav_v2_world_tests.rs`?**
  _High betweenness centrality (0.107) - this node is a cross-community bridge._
- **What connects `Current`, `Lower`, `Upper` to the rest of the system?**
  _393 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09267793138760881 - nodes in this community are weakly interconnected._
- **Why does `d3()` connect `DynamicObstacle` to `landscape/mod.rs`, `SensedEntity`, `vertical_recovery.rs`, `Geometry`, `IndoorNavMesh`, `session_hazards.rs`, `AgentState`, `director/mod.rs`, `adapters.rs`, `ReachabilityTable`, `wf_autopilot/src/lib.rs`, `make_base_input`, `director/mod.rs`, `executor.rs`, `nav_v2_world_tests.rs`, `pipeline.rs`, `Local3DPath`?**
  _High betweenness centrality (0.022) - this node is a cross-community bridge._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.06278538812785388 - nodes in this community are weakly interconnected._
- **Why does `MovementProfile` connect `MovementProfile` to `abilities.rs`, `tas_core_tests.rs`, `SceneDump`, `nav_v2_adapters_tests.rs`, `evaluate_live_mission`, `nav_v2_executor_tests.rs`, `nav_v2_vertical_recovery_tests.rs`, `execute_run`, `AgentState`, `tas_abilities_tests.rs`, `AgentState`, `engine.rs`, `UnifiedTasConfig`, `wf_autopilot/src/lib.rs`, `make_base_input`, `executor.rs`, `eval_single`, `pipeline.rs`?**
  _High betweenness centrality (0.021) - this node is a cross-community bridge._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
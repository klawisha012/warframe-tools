# Graph Report - warframe-tools  (2026-12-08)

## Corpus Check
- 164 files · ~324,851 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 1 file(s) not represented in the graph (top: .ico 1)

## Summary
- 4866 nodes · 11830 edges · 205 communities (185 shown, 20 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 608 edges (avg confidence: 0.82)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `153bba34`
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
- ReplaySender
- HeightMapGrid
- Warframe Tools
- indoor_navmesh_router_tests.rs
- IndoorNavMesh
- vitals.rs
- devDependencies
- live.rs
- nav_v2_vertical_recovery_tests.rs
- DynamicObstacle
- uinput_linux.rs
- modal_worker.rs
- compilerOptions
- abilities.rs
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- Iso
- async_writer.rs
- reader.rs
- WorkerId
- input_lease.rs
- build_static_overlay_buffers
- ReachabilityTable
- UnifiedTasConfig
- arrival.rs
- minigames_tests.rs
- FakeMem
- director/mod.rs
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
- ParkourLinkSpec
- nav_v2_executor_tests.rs
- triangulate.rs
- dev_api.rs
- DecisionFrame
- wf-replay/src/main.rs
- EeLogParser
- replay_3d.rs
- bake_tile_polymesh_with_solids
- Process
- PxPerRadCalibrator
- InputLeaseOwner
- eelog.rs
- Name
- MockBackend
- wf_recast_shim.cpp
- read_visual_static
- director_tests.rs
- ui_vision.rs
- pipeline.rs
- adapters.rs
- physx.rs
- landscape/mod.rs
- arbiter.rs
- wfs3_navmesh_bench.rs
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ModalAction
- TasAction
- ocr_worker.py
- TelemetrySanitizer
- capture.rs
- game_window
- Kind
- test_sig_scanner.py
- execute_run
- Rust overlay
- ExportTests
- RgbaFrame
- InteractiveBarrierKind
- Навигация и маршрут на миникарте
- entity_dump.py
- wf_spatial/src/physics.rs
- recast_ffi_tests.rs
- root_cause.rs
- ProcessDiscoveryTests
- triage-labels.md
- TileCoord
- GeometrySnap
- ReplaySession
- SCurveCameraArbiter
- nav_v2_world_tests.rs
- WfTilePolyMesh
- reachability_tests.rs
- CarryItemKind
- String
- LocomotionTab
- WfQueryFilter
- WorkerId
- Issue tracker: GitHub
- wf_recast_shim.h
- SceneDump
- sys_input_linux.rs
- adapters.rs
- world_shims.rs
- start_planner_thread
- ReachabilityTable
- WfSolidBox
- Domain Docs
- runtime/mod.rs
- audit_route_3d
- MovementProfile
- FakeProcess
- evaluate_live_mission
- wf-dev/src/main.rs
- AStarNode
- MissionDirector
- .with_backend
- .read_dynamic_near
- solve_corpus_board
- executor.rs
- Handoff: кросс-платформенная поддержка Linux + Wayland + KDE
- eval_single
- SkillState
- GlRenderer
- replay_geo.rs
- TasTelemetry
- HackOutput
- sense_capabilities_with_suit
- build_tune_set_patch
- format_hud_waypoint
- compare.rs
- extract_hud_waypoint_with_mem
- DesyncObserver
- Item
- InteractiveMarker
- RuntimeRvas
- .capsule_sweep
- CollisionDisplay
- FakeMem
- WfOffMeshLink
- RcGuard
- CapabilitySnapshot
- FrameKind
- camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider
- HudWaypointKind
- tas/mod.rs
- draw_dynamic_target_labels
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- build_level_buffers
- Decision
- TaskAtomKind
- InputBackend
- WfCorridorPortal
- save_default_tas_toml
- WfBakeConfig
- .module_info
- WeaponSlot
- cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields
- 3. Как проверять
- InteractiveMarkerKind
- HackFaction
- ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека
- SelectedObjGuard
- KeybindsConfig
- ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam
- ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment)
- ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision
- ADR-0027: Corridor Maneuver Plan и Action Safety Tube
- ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 185 edges
2. `DynamicObstacle` - 56 edges
3. `DecisionFrame` - 53 edges
4. `V` - 53 edges
5. `Local3DPath` - 51 edges
6. `ReachabilityTable` - 48 edges
7. `TasAction` - 46 edges
8. `IndoorNavMesh` - 44 edges
9. `SkillContext` - 44 edges
10. `SkillDirective` - 44 edges

## Surprising Connections (you probably didn't know these)
- `План внедрения` --references--> `Process`  [INFERRED]
  docs/adr/0029-cross-platform-linux-wayland-kde.md → tools/dumper/wfmem.py
- `1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)` --references--> `FrameAbilityToggles`  [INFERRED]
  ARCHITECTURE.md → apps/wf-overlay/src/types.ts
- `1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)` --references--> `LocomotionStateDto`  [INFERRED]
  ARCHITECTURE.md → apps/wf-overlay/src/types.ts
- `4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4)` --references--> `LocomotionPolicy`  [INFERRED]
  GLOSSARY.md → apps/wf-overlay/src/types.ts
- `4.2. Протяжка через протокол и конфиг (минимальный дифф)` --references--> `OverlaySnapshot`  [INFERRED]
  docs/research/node-variant-vision-overlay.md → apps/wf-overlay/src/types.ts

## Import Cycles
- 1-file cycle: `apps/warframe-tas/src/main.rs -> apps/warframe-tas/src/main.rs`
- 2-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 2-file cycle: `apps/wf-dev/src/replay_cmd.rs -> apps/wf-dev/src/replay_geo.rs -> apps/wf-dev/src/replay_cmd.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/barriers.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/barriers.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/entity_predicates.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/entity_predicates.rs`
- 2-file cycle: `crates/wf_mem/src/lib.rs -> crates/wf_mem/src/sys_proc_linux.rs -> crates/wf_mem/src/lib.rs`
- 2-file cycle: `crates/wf_mem/src/lib.rs -> crates/wf_mem/src/sys_x11_linux.rs -> crates/wf_mem/src/lib.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_autopilot/src/abilities.rs -> crates/wf_autopilot/src/physics.rs -> crates/wf_autopilot/src/abilities.rs`
- 2-file cycle: `crates/wf_proto/src/contracts.rs -> crates/wf_proto/src/lib.rs -> crates/wf_proto/src/contracts.rs`
- 2-file cycle: `apps/warframe-tas/src/runtime/input_lease.rs -> apps/warframe-tas/src/runtime/uinput_linux.rs -> apps/warframe-tas/src/runtime/input_lease.rs`
- 2-file cycle: `crates/wf_autopilot/src/guards/mod.rs -> crates/wf_autopilot/src/guards/safety.rs -> crates/wf_autopilot/src/guards/mod.rs`
- 2-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/lib.rs`
- 2-file cycle: `crates/wf_proto/src/lib.rs -> crates/wf_proto/src/workers.rs -> crates/wf_proto/src/lib.rs`
- 2-file cycle: `apps/wf-dev/src/live.rs -> apps/wf-dev/src/main.rs -> apps/wf-dev/src/live.rs`
- 3-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_autopilot/src/director/barriers.rs -> crates/wf_autopilot/src/director/entity_predicates.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/barriers.rs`

## Communities (205 total, 20 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.09
Nodes (49): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+41 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.06
Nodes (48): SkillContext, SkillDirective, SkillExtension, SkillTickInput, CompositeNavV2Extension, ActiveClimb, ActiveDrop, ActiveStaticRecovery (+40 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.06
Nodes (39): BallisticProfileDto, CameraArbiterDto, CtrlRequest, DEFAULT_PORT, DumpRequest, DumpResponse, DynamicObstacleDto, Hotspot (+31 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.05
Nodes (37): apply_overlay_mode(), daemon_port_defaults_and_validates(), DEFAULT_DAEMON_PORT, get_daemon_port(), HUD_SIZE, MAIN_WINDOW_LABEL, MODE_CHANGED_EVENT, ModeChangedPayload (+29 more)

### Community 5 - "replay.rs"
Cohesion: 0.09
Nodes (34): seam2_wfs3_async_roundtrip_hotspot_sectors_and_route_version_continuity(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+26 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (29): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts(), FrameKind (+21 more)

### Community 7 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 8 - "replay_inspector.rs"
Cohesion: 0.16
Nodes (20): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+12 more)

### Community 9 - "Process"
Cohesion: 0.30
Nodes (13): build_frame_with(), Capture, capture(), capture_with(), header(), Process, R, read_door_box() (+5 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.11
Nodes (33): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), CEILING_RAY_FLOOR_EPS_M, CEILING_RAY_TOP_M (+25 more)

### Community 11 - "KeySequencer"
Cohesion: 0.16
Nodes (5): KeySequencer, .MAX_FRAME_DT_MS, .MAX_PHASE_MS, .MIN_FRAME_DT_MS, .MIN_PHASE_MS

### Community 12 - "minigames.rs"
Cohesion: 0.09
Nodes (28): angular_diff_rad(), CIPHER_FALLBACK_TIMEOUT_S, CONSOLE_SOLVER_TIMEOUT_S, CORPUS_HEX_PITCH_H, CORPUS_INTERNAL_EDGES, CorpusClick, CorpusSolution, GRINEER_HIT_TOLERANCE_RAD (+20 more)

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
Cohesion: 0.13
Nodes (22): classify_post_node_click_retries_rollover_and_picks_mission_variant(), box_at(), classify_post_node_click(), classify_post_node_click_handles_confirm_retry_and_launched(), classify_post_node_click_picks_normal_row_over_fissure_nightmare_kuva_alert_sortie(), CONFIRM_LABELS, COUNTDOWN_LABELS, DEFAULT_MAX_STEPS (+14 more)

### Community 17 - "contracts.rs"
Cohesion: 0.14
Nodes (15): FastPose, FrameAbilityToggles, FrameSourceMode, AbilitiesOff, Auto, Manual, HackMode, AutoCipherWithFallback (+7 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.10
Nodes (15): CREATE_NO_WINDOW, OCR_ENGINE_NAME, OCR_PYTHON, OCR_WORKER_SCRIPT, OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker (+7 more)

### Community 19 - "ffi.rs"
Cohesion: 0.13
Nodes (23): DetourNavMesh, link_cost_trampoline(), wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_portal_corridor() (+15 more)

### Community 20 - "engine.rs"
Cohesion: 0.03
Nodes (19): build_scene_dump(), CLOSE_BLOCK_CLEARANCE_M, ExportWorldJob, HOLDING_ASCEND, MAX_TRACE_SAMPLES, parse_vk_code(), parse_vk_code_handles_function_keys_end_and_letters(), PLANNER_PANICKED (+11 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "wf_autopilot/src/lib.rs"
Cohesion: 0.07
Nodes (47): map_weapon_state(), compute_ground_wasd(), SCAN_CTRL, SCAN_SHIFT, SCAN_SPACE, CombatAction, Melee, None (+39 more)

### Community 23 - "sys_proc_linux.rs"
Cohesion: 0.13
Nodes (16): ee_log_candidates(), ee_log_derives_from_wine_prefix_and_env_override_wins(), ee_log_path(), ee_log_picks_newest_existing_profile_log(), ee_users_dir(), game_ee_log_path(), GAME_EXE, MapEntry (+8 more)

### Community 24 - "sys_x11_linux.rs"
Cohesion: 0.19
Nodes (18): active_window_id(), active_window_pid(), alive(), Candidate, client_rect(), dead(), desktop_size(), desktop_size_does_not_panic() (+10 more)

### Community 25 - "make_base_input"
Cohesion: 0.26
Nodes (11): PredictiveArbiterInput<'static>, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter(), end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link(), end_to_end_landscape_bridge_routes_open_world_and_triggers_archwing(), end_to_end_locked_door_escalates_without_rebuild_storm_and_clears_on_unlock() (+3 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.08
Nodes (20): cli_arg_value(), CloseHandle(), CreateMutexW(), D3DKMTSetProcessSchedulingPriorityClass(), ERROR_ALREADY_EXISTS, GetAsyncKeyState(), GetCurrentProcess(), GetLastError() (+12 more)

### Community 27 - "session_hazards.rs"
Cohesion: 0.06
Nodes (31): DOOR_APPROACH_RANGE_M, DOOR_MATCH_RADIUS_M, DOOR_OPEN_MOVE_M, DOOR_STUCK_TIMEOUT_S, DOOR_TRACK_STALE_S, DoorApproachTrack, HazardDetector, HazardTickInput (+23 more)

### Community 28 - "InputRequest"
Cohesion: 0.40
Nodes (5): InputRequest, Click, Key, Move, Type

### Community 29 - "wf_mem/src/lib.rs"
Cohesion: 0.09
Nodes (24): scan_to_evdev_exact_values(), active_window(), classify_hitproxy_weakpoint_multiplier(), find_game_window(), hitproxy_classifier_filters_generic_and_ranks_weakspots(), is_selected(), label(), LIVE (+16 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (37): ControlPanel(), isWeb(), renderActiveTab(), renderPrimaryActions(), showLabels(), FLAT_TABS, NAV_GROUPS, NavGroupDef (+29 more)

### Community 31 - "ReplaySender"
Cohesion: 0.10
Nodes (11): IncidentRecord, ReplayEvent, DecisionTick, FinishRun, FlushAndClose, Incident, RouteUpdate, StartRun (+3 more)

### Community 32 - "HeightMapGrid"
Cohesion: 0.14
Nodes (8): cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), find_forward_cave_portal(), HeightMapGrid, nominal_surface_y(), overhead_ceiling_clearance(), terrain_sky_router_routes_3_2km_across_140m_ridge_and_avoids_cliffs_and_deep_lake(), TerrainSkyRouter, Geometry

### Community 33 - "Warframe Tools"
Cohesion: 0.11
Nodes (19): applyLocalTune(), handleTune(), FrameAbilityToggles, FrameSourceMode, LocomotionPolicy, LocomotionStateDto, 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), Decision (+11 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.10
Nodes (34): guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), audit_corridor_clips(), plan_indoor_corridor(), mark_respawn_pits(), plan_indoor_navmesh(), LinkCostFn, StraightPathStep (+26 more)

### Community 35 - "IndoorNavMesh"
Cohesion: 0.10
Nodes (10): FUNNEL_MAX_INWARD_PULL_M, FUNNEL_PORTAL_PULL_RATIO, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, LinkMap, PenaltyMap, U32FastHasher (+2 more)

### Community 37 - "vitals.rs"
Cohesion: 0.13
Nodes (26): decode_enc_f32(), decode_enc_i32(), decode_enc_i32_and_f32_roundtrip_and_reject_bad_shadow(), decode_enc_u16(), decode_enc_u16_matches_live_paris_probe(), deref_handle(), KEY_F32, KEY_I32 (+18 more)

### Community 38 - "devDependencies"
Cohesion: 0.08
Nodes (31): dependencies, solid-js@^1.9.5, @tauri-apps/api@^2.5.0, devDependencies, jsdom@^26.1.0, @solidjs/testing-library@^0.8.10, tailwindcss@^4.1.4, @tailwindcss/vite@^4.1.4 (+23 more)

### Community 39 - "live.rs"
Cohesion: 0.30
Nodes (19): abort_to_orbiter(), exec_mission_step(), handle_live_cmd(), is_already_in_mission(), is_mission_loaded_state(), is_orbiter_state(), launch_mission_vision(), launch_steps() (+11 more)

### Community 40 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.21
Nodes (18): guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing(), hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route(), hazard_recovery_exits_updraft_column_with_single_lateral_air_roll_and_zero_vertical_oscillation(), hazard_recovery_static_pin_exempts_stop_goal_interact_and_opening_door_under_1_2s() (+10 more)

### Community 41 - "DynamicObstacle"
Cohesion: 0.06
Nodes (31): CorridorRebuildEvent, GoalChanged, HazardIntersected, Initial, OffCorridor, direct_fallback_path(), GOAL_ON_CORRIDOR_XZ_M, GOAL_ON_CORRIDOR_Y_M (+23 more)

### Community 42 - "uinput_linux.rs"
Cohesion: 0.05
Nodes (50): ABS_X, ABS_Y, BTN_BACK, BTN_LEFT, BTN_RIGHT, char_events(), char_key(), cursor_events() (+42 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.08
Nodes (32): EndlessVoteResolution, evaluate_modal_frame(), FALLBACK_CONTINUE_VH, FALLBACK_EXTRACT_VH, MAX_POLL_HZ, MIN_POLL_HZ, modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared() (+24 more)

### Community 44 - "compilerOptions"
Cohesion: 0.12
Nodes (15): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+7 more)

### Community 45 - "abilities.rs"
Cohesion: 0.07
Nodes (20): AbilityBuildParams, clear_los_range_m(), should_cancel_gauss_rush(), step_archwing_6dof(), step_kdrive_turn(), wrap_pi(), norm2(), norm3() (+12 more)

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 47 - "Iso"
Cohesion: 0.25
Nodes (18): triangulate_region(), ID, Iso, assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union() (+10 more)

### Community 48 - "async_writer.rs"
Cohesion: 0.10
Nodes (10): async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, DEFAULT_CTRL_CAPACITY, DEFAULT_FRAME_CAPACITY, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), minimal_scene(), SharedCounters, temp_dir() (+2 more)

### Community 49 - "reader.rs"
Cohesion: 0.06
Nodes (41): ACTIVE_FLAG, blocks_movement(), camera_axes(), CAMERA_VTABLE_RVA, categories(), client_rect(), ClientToScreen(), collect_window() (+33 more)

### Community 50 - "WorkerId"
Cohesion: 0.11
Nodes (6): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker, GrineerSolverWorker, NarmerSolverWorker

### Community 51 - "input_lease.rs"
Cohesion: 0.16
Nodes (9): KeyIn, MouseIn, PlatformInputBackend, prime_platform_device(), RawIn, RawInData, SendInput(), SetCursorPos() (+1 more)

### Community 52 - "build_static_overlay_buffers"
Cohesion: 0.10
Nodes (21): AB_ROUTE_Y_OFFSET, above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, BORDER_Y_OFFSET (+13 more)

### Community 53 - "ReachabilityTable"
Cohesion: 0.05
Nodes (49): pricer_without_wall_hop(), aerial_caps(), AIRBORNE_LINK_CAP, BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), DEDUP_RADIUS_M (+41 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.13
Nodes (16): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, Json, Toml, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), LOCOMOTION_KEYS (+8 more)

### Community 55 - "arrival.rs"
Cohesion: 0.05
Nodes (43): AIR_HARD_LANDING_VY_M_S, AIR_HOT_SPEED_M_S, ARRIVAL_ENGAGE_DIST_XZ_M, ARRIVAL_MAX_DY_M, ArrivalDecision, BRAKE_DECEL_M_S2, COMBAT_STANDOFF_ADVANCE_RELEASE_M, COMBAT_STANDOFF_BACKSTEP_RELEASE_M (+35 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.07
Nodes (6): default_corpus_hex_centers(), scancode_for_key_name(), console_hacking_worker_routes_by_faction_and_falls_back_auto_to_cipher_on_solver_failure(), console_solver_workers_expose_expected_ids_and_solve_each_faction(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore(), INTERNAL_EDGES

### Community 58 - "director/mod.rs"
Cohesion: 0.11
Nodes (22): BarrierAction, BOUNTY_CONFIRM_NORM, bounty_tier_slot_norm(), CAPTURE_TO_EXTERMINATE_FALLBACK_S, chase_atom(), DirectorConfig, DirectorDecision, HACK_CENTER_NORM (+14 more)

### Community 59 - "tick"
Cohesion: 0.26
Nodes (11): project(), rarity(), Shared, f32_at(), finite(), PHYSX_TARGET, publish(), sleep_unless() (+3 more)

### Community 60 - "App.tsx"
Cohesion: 0.12
Nodes (36): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+28 more)

### Community 61 - "replay_cmd.rs"
Cohesion: 0.27
Nodes (14): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics(), replay_report_loads_wfs3_by_default_and_respects_geometry_flags(), replay_slice_omits_candidates_and_probes_by_default_and_includes_on_flag() (+6 more)

### Community 62 - "tauri.conf.json"
Cohesion: 0.12
Nodes (15): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+7 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.29
Nodes (3): ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences, Considered Options

### Community 64 - "capability_reader.rs"
Cohesion: 0.09
Nodes (11): ARCHWING_MOUNT_RADIUS_M, CARRYABLE_ATTACH_RADIUS_M, classifies_all_six_warframes_and_generic_fallback(), detects_carryable_attachment_and_nullifier_bubble_proximity(), FRAME_SARYN, NULLIFIER_BUBBLE_RADIUS_M, obj(), OPERATOR_ACTIVE_RADIUS_M (+3 more)

### Community 65 - "SensedEntity"
Cohesion: 0.13
Nodes (28): BarrierEvaluation, is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher() (+20 more)

### Community 66 - "default.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 67 - "Geometry"
Cohesion: 0.14
Nodes (33): dxz(), point_in_aabb(), seg_hits_aabb(), SMOOTH_CLEARANCE_MIN_M, build_segment_metadata_cached(), CLEAR_TARGET_M, CLIP_GUARD_THRESHOLD_M, crouch_corridor_sweep() (+25 more)

### Community 68 - "guard_orchestrator_tests.rs"
Cohesion: 0.05
Nodes (27): GuardContext, GuardOrchestrator, .TIER_ORDER, GuardWorker, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard (+19 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.22
Nodes (8): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), read_linked_effect_pos(), _read_u32(), _read_u64(), _read_vec3()

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (7): _longest_anchor(), parse_pattern(), parse_pe_sections(), resolve_rip_rva(), scan_pattern(), scan_rvas(), to_cs2_offsets()

### Community 73 - "ParkourLinkSpec"
Cohesion: 0.13
Nodes (17): detect_popup_barrier_vault(), find_upcoming_parkour_segment(), synthesize_link_from_segment(), AREA_HAZARD, AREA_LOW_CEIL, AREA_PARKOUR, AREA_PIT, AREA_WALKABLE (+9 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.25
Nodes (16): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_high_speed_wall_slam_even_with_air_jump_remaining(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor(), curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall() (+8 more)

### Community 75 - "triangulate.rs"
Cohesion: 0.28
Nodes (29): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+21 more)

### Community 76 - "dev_api.rs"
Cohesion: 0.05
Nodes (55): global_input_lease(), key_to_scancode(), append_ocr_log(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_summary() (+47 more)

### Community 77 - "DecisionFrame"
Cohesion: 0.17
Nodes (16): add3(), append_player_geometry(), compute_camera_vp(), desired_follow_geometry(), dir_from_yaw_pitch(), draw_3d_viewport(), frame_eye(), handle_camera_input() (+8 more)

### Community 78 - "wf-replay/src/main.rs"
Cohesion: 0.12
Nodes (8): apply_theme(), inspected_key(), InspectedKey, main(), ReplayApp, sync_layer_visibility(), sync_layer_visibility_syncs_dynamic_obstacles_and_3d(), Frame

### Community 79 - "EeLogParser"
Cohesion: 0.16
Nodes (12): EeLogEvent, BountyStageChanged, EndlessRotationPrompt, MissionControlReady, MissionOutcome, WaveOrRoundCompleted, intro_cinematic_retries_skip_with_space_until_stop_or_control_ready(), parse_u32_after_ci() (+4 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.08
Nodes (38): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_targets(), append_dynamic_targets_emits_geometry_for_npcs_and_combat_target(), append_inspected_highlight() (+30 more)

### Community 81 - "bake_tile_polymesh_with_solids"
Cohesion: 0.11
Nodes (20): bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), flatten_soup(), RawTileData, TilePolyMesh, wf_bake_tile(), wf_bake_tile_polymesh() (+12 more)

### Community 82 - "Process"
Cohesion: 0.27
Nodes (4): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process

### Community 83 - "PxPerRadCalibrator"
Cohesion: 0.25
Nodes (6): PxPerRadCalibrator, .MAX_OBS_RAD, .MAX_PX_PER_RAD, .MIN_OBS_RAD, .MIN_PX_PER_RAD, .MIN_SENT_PX

### Community 85 - "InputLeaseOwner"
Cohesion: 0.13
Nodes (10): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<B>, InputLeaseOwner, CinematicSkip, DevApiOrLauncher, FocusGuard, Gameplay, None (+2 more)

### Community 86 - "eelog.rs"
Cohesion: 0.11
Nodes (20): arm(), ARMED_WINDOW, cinematic_skip_routes_through_input_lease_and_respects_priority(), CINEMATIC_SKIP_TTL, dispatch_cinematic_skip_key(), eelog_override_wins_and_fallback_used_only_without_it(), eelog_path(), eelog_reopen_detects_file_replacement_even_when_new_file_is_larger() (+12 more)

### Community 87 - "Name"
Cohesion: 0.47
Nodes (6): Name, describe(), Entry, Frame, Registry, snapshot_names()

### Community 88 - "MockBackend"
Cohesion: 0.25
Nodes (7): MockBackend, MockEvent, CursorPos, Key, MouseBtn, MouseRel, Unicode

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.10
Nodes (15): WfNavMesh, WfNavMeshQuery, wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path() (+7 more)

### Community 90 - "read_visual_static"
Cohesion: 0.21
Nodes (6): AVATAR_TRACKER, AvatarTracker, capture_visual_static(), read_visual_static(), refresh_geometry(), VISUAL_MESH_CACHE

### Community 91 - "director_tests.rs"
Cohesion: 0.13
Nodes (14): blocking_orokin_pressure_plate_routes_walk_over_and_cools_down_while_ignoring_side_traps(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), endless_vote_modal_clicks_battle_until_target_rotations_then_extract(), ent(), mid_mission_lotus_capture_to_exterminate_and_lockdown_reset_stop_gates_preserving_session_pits(), mobile_defense_and_carryables_pick_up_datamass_before_console_and_defend(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue() (+6 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.13
Nodes (24): CorpusHexExtraction, edit_distance(), extract_corpus_hex_masks(), extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), find_ui_label(), fold_homoglyph() (+16 more)

### Community 93 - "pipeline.rs"
Cohesion: 0.09
Nodes (10): GOAL_CHANGED_DIST_M, SCAN_ARCHWING_LAUNCHER, SCAN_KDRIVE_LAUNCHER, CompositeNavV2Extension<'a, 'b>, GRAVITY_M_S2, LANDSCAPE_OFF_CORRIDOR_XZ_M, min_dist_xz_to_polyline(), NavV2Pipeline (+2 more)

### Community 94 - "adapters.rs"
Cohesion: 0.05
Nodes (37): FLIGHT_BOOST_MIN_CHORD_M, flight_capsule_clear(), FLIGHT_LOS_SCAN_M, FLIGHT_STANDARD_CAPSULE_R_M, FLIGHT_TITANIA_CAPSULE_R_M, FLIGHT_WALL_REPULSION_CLR_M, GAUSS_RUSH_MIN_STRAIGHT_M, LANDSCAPE_DOORWAY_WIDTH_M (+29 more)

### Community 95 - "physx.rs"
Cohesion: 0.07
Nodes (27): CELL, classify_dynamic_box(), DYN_MIN_EXTENT, DYN_MOVEMENT_BITS, dynamic_obstacle_filter_keeps_void_barriers_and_doors_while_excluding_npcs_and_view_meshes(), FLAG_TRIGGER, geometry_from_shapes_handles_extreme_and_non_finite_bounds(), GeomSnap (+19 more)

### Community 96 - "landscape/mod.rs"
Cohesion: 0.09
Nodes (23): build_synthetic_4km_landscape(), CELL_DEEP_WATER, CELL_HAS_GROUND, CELL_HOLE, CELL_TALL_OBSTACLE, detect_world_topology(), GroundTrack, has_terrain_heightfield() (+15 more)

### Community 97 - "arbiter.rs"
Cohesion: 0.06
Nodes (42): CursorModeStepOutput, DEFAULT_MAX_ACCEL_RAD_S2, DEFAULT_PRE_ALIGN_CONE_RAD, SCurveStepOutput, CALIB_SETTLE_MS, FlatInputOwner, CombatAim, Interact (+34 more)

### Community 98 - "wfs3_navmesh_bench.rs"
Cohesion: 0.11
Nodes (13): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+5 more)

### Community 99 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.20
Nodes (9): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), Дефект 1 (главная причина): промах детектора `has_special_variant`, Дефект 2 (каскадное ложное срабатывание / зацикливание): fallback в `classify_post_node_click`, Дефект 3 (скрытый баг выбора строки): `find_ui_label` кликнет **в Разрыв вместо обычной миссии**, даже если добавить `"разрыв"`, Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`, Ключевые крайние случаи (EN + RU) (+1 more)

### Community 100 - "ModalAction"
Cohesion: 0.22
Nodes (9): ModalAction, CipherBlocked, ConfirmBounty, ManualHackSolve, None, PressCipherHotkey, SelectBountyTier, VoteBattle (+1 more)

### Community 101 - "TasAction"
Cohesion: 0.09
Nodes (19): is_impulse_aligned(), TasAction, AbilityCast, AimGlide, AirRoll, BrakeDoubleJump, BulletJump, DoubleJump (+11 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.12
Nodes (14): _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr(), _probe_active_provider() (+6 more)

### Community 103 - "TelemetrySanitizer"
Cohesion: 0.25
Nodes (4): TelemetrySanitizer, .MAX_CAM_DT_S, .MAX_LIVE_CLEARANCE_M, .MIN_CAM_DT_S

### Community 105 - "capture.rs"
Cohesion: 0.05
Nodes (49): bgra_to_rgba(), BI_RGB, BitBlt(), bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_area(), capture_area_wire_format_matches_kwin_signature() (+41 more)

### Community 106 - "game_window"
Cohesion: 0.36
Nodes (8): all_types(), build_frame(), EnumWindows(), game_window(), live_dynamic_masks(), live_enemies(), live_geometry(), live_snapshot()

### Community 107 - "Kind"
Cohesion: 0.11
Nodes (18): Geom, Box, Capsule, Convex, Height, Mesh, Sphere, info() (+10 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.13
Nodes (8): classes_from_snapshot(), code(), export(), rust_offsets_code(), _build_synthetic_pe(), _pack_rip_disp32(), SigScannerTests, place()

### Community 109 - "execute_run"
Cohesion: 0.08
Nodes (17): apply_ctrl(), build_trace_report(), execute_reload(), execute_run(), clear_trace(), current_or_last_replay_id(), is_active(), parse_profile() (+9 more)

### Community 112 - "RgbaFrame"
Cohesion: 0.14
Nodes (13): capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), gdi_capture_count(), live_kwin_capture_screen_corner(), NormRect, .FULL, rgba_frame_to_rgb_image_preserves_channels() (+5 more)

### Community 113 - "InteractiveBarrierKind"
Cohesion: 0.24
Nodes (8): TypedMissionFlags, InteractiveBarrier, InteractiveBarrierKind, ConsoleX, DestructibleGrate, ForceHazard, PressurePlate, ManeuverCandidate

### Community 115 - "entity_dump.py"
Cohesion: 0.23
Nodes (14): _active_rvas(), capture(), find_warframe_pid(), header(), main(), names(), ProcessEntry32W, qword() (+6 more)

### Community 116 - "wf_spatial/src/physics.rs"
Cohesion: 0.09
Nodes (25): AIR, Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), DT, FLAT, Floor, grounded_body() (+17 more)

### Community 117 - "recast_ffi_tests.rs"
Cohesion: 0.29
Nodes (7): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 118 - "root_cause.rs"
Cohesion: 0.11
Nodes (19): HotspotGeometryContext, normalize_action_name(), ReplayHotspot, aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind (+11 more)

### Community 121 - "TileCoord"
Cohesion: 0.06
Nodes (30): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, IndoorNavMeshDriver, BatchMockDriver, BatchSnapshot, drop_shuts_down_cleanly_while_idle_and_while_baking(), empty_geom() (+22 more)

### Community 122 - "GeometrySnap"
Cohesion: 0.15
Nodes (8): capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), GeometrySnap, Mesh, Mesh, mesh_bvh_binary_and_geometry_snap_binary_roundtrip_and_raycast_normal(), mesh_bvh_handles_degenerate_and_deep_meshes_without_stack_overflow(), Node, wfg2_roundtrip_preserves_heightfield_holes_and_convex_verts_faces()

### Community 124 - "SCurveCameraArbiter"
Cohesion: 0.12
Nodes (3): HARD_MAX_ACCEL_RAD_S2, SCurveCameraArbiter, SCurveConfig

### Community 125 - "nav_v2_world_tests.rs"
Cohesion: 0.16
Nodes (7): build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected(), respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only(), tick_input(), updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh()

### Community 127 - "WfTilePolyMesh"
Cohesion: 0.12
Nodes (21): bake_tile_polymesh_internal(), build_tile_data_internal(), WfTilePolyMesh, wf_bake_tile(), wf_bake_tile_polymesh(), wf_free_tile_polymesh(), wf_polymesh_build_tile_data(), WfSolidConvex (+13 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.12
Nodes (3): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 129 - "CarryItemKind"
Cohesion: 0.22
Nodes (8): is_pickup_for_item(), is_socket_for_item(), CarryItemKind, Amphora, CoolantCanister, DataMass, PowerCell, VoidKey

### Community 130 - "String"
Cohesion: 0.09
Nodes (26): aggregate_batch(), append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dir_size_bytes(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_obs_fingerprint(), dyn_targets_fingerprint() (+18 more)

### Community 131 - "LocomotionTab"
Cohesion: 0.47
Nodes (6): LocomotionTab(), selectFrameSourceMode(), selectManualFrame(), toggleFrameAbility(), frameToToggleField(), frameToTuneKey()

### Community 132 - "WfQueryFilter"
Cohesion: 0.12
Nodes (12): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+4 more)

### Community 133 - "WorkerId"
Cohesion: 0.09
Nodes (23): WorkerId, Archwing, ConsoleCipher, ConsoleCorpus, ConsoleGrineer, ConsoleNarmer, Gauss, KDrive (+15 more)

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.08
Nodes (22): WfNavMesh, WfNavMeshQuery, WfTilePolyMesh, WfBorderEdge, a, b, outward_xz, poly_ref (+14 more)

### Community 136 - "SceneDump"
Cohesion: 0.18
Nodes (6): binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), SCENE_MAGIC, SceneDump, SceneMeta, SceneMetaOwned, wfs3_loader_rejects_legacy_wfs2_json_and_garbage()

### Community 137 - "sys_input_linux.rs"
Cohesion: 0.12
Nodes (30): BITMAP_LEN, daemon_hotkeys_and_ioctl_number_match_kernel_headers(), device_bitmap(), device_bitmap_rejects_a_file_that_is_not_an_evdev_node(), Devices, DEVICES, evdev_to_vk(), event_paths() (+22 more)

### Community 138 - "adapters.rs"
Cohesion: 0.07
Nodes (29): AbilityTrigger, any_frame_ability_allowed(), FlightFollowCorridor, FlightFollowDecision, FlightKind, Archwing, Sharkwing, Titania (+21 more)

### Community 139 - "world_shims.rs"
Cohesion: 0.13
Nodes (14): blocks_view(), COLLISION, DYNAMIC_OBSTACLES, foreground_pid(), game_focused(), GEOM, GetAsyncKeyState(), GetForegroundWindow() (+6 more)

### Community 140 - "start_planner_thread"
Cohesion: 0.14
Nodes (15): http_removed_map_and_tiles_return_404_and_pure_3d_endpoints_succeed(), build_nav_v2_replay_records(), directive_slot(), EngineHandles, GetForegroundWindow(), locomotion_toml_save_and_load_roundtrip_preserves_other_keys(), nav_v2_bj_reject(), sector_id_for_pos() (+7 more)

### Community 141 - "ReachabilityTable"
Cohesion: 0.10
Nodes (25): DXZ_COLS, DXZ_MAX, DY_MAX, DY_MIN, DY_ROWS, fill_interior_gaps(), GRID_STEP, MAX_PITCH_RAD (+17 more)

### Community 142 - "WfSolidBox"
Cohesion: 0.25
Nodes (8): WfSolidBox, aabb_hi, aabb_lo, axis_x, axis_y, axis_z, center, half

### Community 143 - "Domain Docs"
Cohesion: 0.40
Nodes (4): Before exploring, read these, Domain Docs, Layout, Vocabulary and ADR alignment

### Community 144 - "runtime/mod.rs"
Cohesion: 0.13
Nodes (13): EeLogParser, EeLogState, finish_since(), latest_state(), MissionOutcome, Failed, Succeeded, ready() (+5 more)

### Community 146 - "MovementProfile"
Cohesion: 0.06
Nodes (24): MovementProfile, Flight3D, GaussRush, NovaPortal, OperatorParkour, TitaniaFlight, UniversalParkour, VoltSpeed (+16 more)

### Community 148 - "evaluate_live_mission"
Cohesion: 0.12
Nodes (9): capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), collect_dynamic_targets(), downed_capture_target_during_interact_objective_suppresses_combat(), evaluate_live_mission(), infer_carry_kind(), LiveMissionEval, PlannerDirective (+1 more)

### Community 149 - "wf-dev/src/main.rs"
Cohesion: 0.22
Nodes (15): cli_rejects_removed_tiles_map_and_legacy_flags(), DEFAULT_TAS_PORT, director_cli_flags_build_tune_set_patch_and_validate_bounds(), main(), pure_3d_http_commands_route_audit_world_trace_and_bench_work(), replay_commands_work_in_pure_3d_and_reject_map_subcommands(), run_cmd(), trace_start_sends_keep_query_only_when_flag_is_set() (+7 more)

### Community 151 - "MissionDirector"
Cohesion: 0.16
Nodes (3): ElevatorRide, WorldBarrierWorker, MissionDirector

### Community 152 - ".with_backend"
Cohesion: 0.33
Nodes (3): InputLeaseManager<PlatformInputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), ttl_expiry_releases_all_and_frees_lease()

### Community 153 - ".read_dynamic_near"
Cohesion: 0.29
Nodes (10): actor_array(), actors(), Sphere, Memory, MeshCache, np_physics(), Rd, Rd<'_, M> (+2 more)

### Community 154 - "solve_corpus_board"
Cohesion: 0.21
Nodes (12): corpus_oob_mask(), is_corpus_single_component(), is_corpus_solved(), rotate_hex_mask_cw(), solve_corpus_board(), solve_corpus_step(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board() (+4 more)

### Community 155 - "executor.rs"
Cohesion: 0.06
Nodes (64): polyline_turn_angle_xz(), resolve_stop_dist(), AheadWindow, angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, Clear (+56 more)

### Community 156 - "Handoff: кросс-платформенная поддержка Linux + Wayland + KDE"
Cohesion: 0.18
Nodes (11): 1. Состояние одной страницей, 2.1. Фаза 5 — калибровка и живые прогоны (нужно явное согласие владельца: автопилот сам играет на его аккаунте), 2.2. Фаза 6 — `wf-overlay` под Wayland, 2.3. Открытые вопросы, 2.4. Осознанно не сделано, 2. Что осталось сделать, 4. Правила, которые нельзя нарушать, 5. Ошибки, которые поймал только живой запуск (+3 more)

### Community 157 - "eval_single"
Cohesion: 0.11
Nodes (20): ArrivalInput, ArrivalTargetKind, Console, ExtractionPad, InteractX, PressurePlate, effective_interact_radius(), airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles() (+12 more)

### Community 158 - "SkillState"
Cohesion: 0.14
Nodes (10): SkillState, AirChain, CornerSlideRoll, FlightFollow, GuidedClimb, GuidedDrop, HazardRecovery, ParkourLaunch (+2 more)

### Community 160 - "replay_geo.rs"
Cohesion: 0.22
Nodes (10): handle_replay_cmd(), handle_replay_cmd_with_store(), box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast() (+2 more)

### Community 161 - "TasTelemetry"
Cohesion: 0.09
Nodes (20): ARBITER_TEL, resolve_nav_v2_worker_and_family(), TasTelemetry, update_action_counters(), ArbiterTelemetry, CameraOwner, CombatFreeFrame, Idle (+12 more)

### Community 162 - "HackOutput"
Cohesion: 0.29
Nodes (5): HackController, HackOutput, idle_active_output(), ModalObservation, resolved_cipher_hotkey()

### Community 163 - "sense_capabilities_with_suit"
Cohesion: 0.30
Nodes (14): classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), dist3(), hierarchy_matches_any(), is_archwing_entity(), is_capability_or_marker_class() (+6 more)

### Community 164 - "build_tune_set_patch"
Cohesion: 0.25
Nodes (10): build_tune_set_patch(), DirectorCliFlags, extract_director_flags(), load_tune_presets_dyn(), parse_bounty_tier_arg(), parse_hack_mode_arg(), parse_rotations_arg(), save_tune_presets_dyn() (+2 more)

### Community 165 - "format_hud_waypoint"
Cohesion: 0.16
Nodes (9): format_objects(), format_report(), format_state(), format_trace_samples(), format_world(), print_report(), format_hud_waypoint(), formats_hud_waypoint_telemetry_line() (+1 more)

### Community 166 - "compare.rs"
Cohesion: 0.26
Nodes (8): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), run_elapsed(), runs_log_file(), compare_and_compare_best_handle_mixed_legacy_and_3d_runs()

### Community 167 - "extract_hud_waypoint_with_mem"
Cohesion: 0.40
Nodes (9): dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem, hier(), marker_doorway_0x6a8_persists_extraction_and_ignores_new_extraction_head_pos(), missing_or_inactive_markers_return_none(), rejects_nan_infinite_zero_and_out_of_range_coordinates() (+1 more)

### Community 168 - "DesyncObserver"
Cohesion: 0.20
Nodes (9): DesyncCorrection, ExitFlightForInteract, None, ResetToParkourAir, DesyncObserver, .ENERGY_STALL_MS, .GRAVITY_DESYNC_MS, .GRAVITY_FALL_VY_M_S (+1 more)

### Community 169 - "Item"
Cohesion: 0.40
Nodes (5): Item, Err, Obj, Skip, Obj

### Community 170 - "InteractiveMarker"
Cohesion: 0.29
Nodes (10): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), InteractiveMarker, latest_capabilities(), LATEST_CAPABILITIES, latest_interactive_markers(), LATEST_MARKERS, markers_cell() (+2 more)

### Community 171 - "RuntimeRvas"
Cohesion: 0.28
Nodes (11): find_pe_section(), refine_vtables_from_memory(), refines_vtables_via_self_handle_cross_ref_when_unmatched(), resolve_rip_rva(), resolve_rvas_from_pe_bytes(), resolve_rvas_from_text(), resolve_rvas_with_mask(), resolves_shifted_rip_relative_signatures_in_text_section() (+3 more)

### Community 172 - ".capsule_sweep"
Cohesion: 0.15
Nodes (22): xform_shape_point(), add(), cell(), conj(), cross(), dot(), inv_dir(), mesh_bvh_finds_the_same_hits_as_brute_force() (+14 more)

### Community 173 - "CollisionDisplay"
Cohesion: 0.50
Nodes (4): CollisionDisplay, Off, Shaded, Wireframe

### Community 174 - "FakeMem"
Cohesion: 0.42
Nodes (3): build_full_fixture(), delegation_flags_and_wrong_vtable_skip_fields_safely(), FakeMem

### Community 175 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 176 - "RcGuard"
Cohesion: 0.17
Nodes (6): RcGuard, chf, cset, dmesh, pmesh, solid

### Community 177 - "CapabilitySnapshot"
Cohesion: 0.18
Nodes (9): PolicyAdapterInput<'a>, default_capability_snapshot(), sense_capabilities_from_snapshot(), CapabilitySnapshot, VehicleKind, Archwing, KDrive, None (+1 more)

### Community 178 - "FrameKind"
Cohesion: 0.18
Nodes (9): FrameKind, Gauss, Generic, Nova, Saryn, Titania, Volt, Wukong (+1 more)

### Community 179 - "camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider"
Cohesion: 0.22
Nodes (9): camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), compute_camera_vp_handles_all_three_modes(), mul_mat4(), mul_mat4_vec4(), perspective_and_look_at_project_center_target_to_origin_ndc(), perspective_mat4(), pick_at_screen_pos_hits_shape_and_misses_empty_space(), shaded_and_edges_only_emit_zero_interior_diagonals_and_respect_layers() (+1 more)

### Community 180 - "HudWaypointKind"
Cohesion: 0.22
Nodes (10): classify_waypoint_kind(), contains_ci(), dist_sq(), extract_hud_waypoint_from_objects(), priority_rank(), HudWaypointKind, Doorway, Extraction (+2 more)

### Community 181 - "tas/mod.rs"
Cohesion: 0.25
Nodes (6): configured_port(), ALL_PROFILES, CONFIG, profile_label(), TasConfig, TELEMETRY

### Community 182 - "draw_dynamic_target_labels"
Cohesion: 0.13
Nodes (14): CameraMode, FirstPerson, Follow, FreeFly, draw_3d_hud_overlay(), draw_dynamic_target_labels(), dynamic_target_color(), project_to_screen() (+6 more)

### Community 183 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.40
Nodes (5): 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 184 - "build_level_buffers"
Cohesion: 0.17
Nodes (16): append_dynamic_obstacles(), append_ribbon_segment(), append_world_dynamic_obstacles(), build_level_buffers(), ceiling_cut_filters_geometry_above_player_plus_height(), cross3(), dot3(), height_ramp_rgb() (+8 more)

### Community 185 - "Decision"
Cohesion: 0.22
Nodes (9): Decision, Критерии проверки каждой фазы, План внедрения, Правила для кода (действуют с Фазы 1), Правило доступа к игре (незаметность), Реестр платформенных заглушек после Фазы 4, Что сделано в Фазе 3, Что сделано в Фазе 4 (+1 more)

### Community 186 - "TaskAtomKind"
Cohesion: 0.18
Nodes (10): TaskAtomKind, CarryToSocket, ChaseKill, EmergencyUnblock, ExploreBountyStage, Extract, HoldOrClearZone, InteractObjective (+2 more)

### Community 188 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 189 - "save_default_tas_toml"
Cohesion: 0.32
Nodes (6): apply_tune_patch(), build_tune_map(), load_config_toml(), save_default_tas_toml(), save_locomotion_to_toml(), tas_toml_path()

### Community 190 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 191 - ".module_info"
Cohesion: 0.33
Nodes (5): CloseHandle(), CreateToolhelp32Snapshot(), Module32FirstW(), Module32NextW(), ModuleEntry

### Community 192 - "WeaponSlot"
Cohesion: 0.40
Nodes (5): WeaponSlot, Melee, Primary, Secondary, Unknown

### Community 193 - "cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields"
Cohesion: 0.33
Nodes (4): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 194 - "3. Как проверять"
Cohesion: 0.33
Nodes (6): 3.1. Тулчейн, 3.2. Перед каждым коммитом, 3.3. Живые тесты (`--ignored`), 3.4. Демон на Linux, 3.5. `wf-overlay`, 3. Как проверять

### Community 195 - "InteractiveMarkerKind"
Cohesion: 0.40
Nodes (5): InteractiveMarkerKind, BountyNpcConversation, CarryablePickup, CipherConsole, ElevatorCallOrSwitch

### Community 196 - "HackFaction"
Cohesion: 0.40
Nodes (5): HackFaction, Corpus, Grineer, Narmer, Unknown

### Community 197 - "ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека"
Cohesion: 0.40
Nodes (4): ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека, Consequences, Considered Options, Context

### Community 200 - "ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam"
Cohesion: 0.50
Nodes (3): ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam, Consequences, Considered Options

### Community 201 - "ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment)"
Cohesion: 0.50
Nodes (3): ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment), Consequences, Considered Options

### Community 202 - "ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision"
Cohesion: 0.50
Nodes (3): ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision, Consequences, Considered Options

### Community 203 - "ADR-0027: Corridor Maneuver Plan и Action Safety Tube"
Cohesion: 0.50
Nodes (3): ADR-0027: Corridor Maneuver Plan и Action Safety Tube, Consequences, Considered Options

### Community 204 - "ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)"
Cohesion: 0.50
Nodes (4): ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton), Consequences, Considered Options, Context

## Knowledge Gaps
- **397 isolated node(s):** `Overlay`, `Left`, `Top`, `OnDemand`, `Current` (+392 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1549 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `HeightMapGrid` to `level_render.rs`, `vertical_recovery.rs`, `adapters.rs`, `wf_autopilot/src/lib.rs`, `make_base_input`, `.read_dynamic_near`, `executor.rs`, `eval_single`, `indoor_navmesh_router_tests.rs`, `IndoorNavMesh`, `DynamicObstacle`, `.capsule_sweep`, `abilities.rs`, `Iso`, `build_static_overlay_buffers`, `ReachabilityTable`, `arrival.rs`, `Geometry`, `nav_v2_executor_tests.rs`, `triangulate.rs`, `DecisionFrame`, `replay_3d.rs`, `bake_tile_polymesh_with_solids`, `pipeline.rs`, `adapters.rs`, `physx.rs`, `landscape/mod.rs`, `wfs3_navmesh_bench.rs`, `TelemetrySanitizer`, `Kind`, `TileCoord`, `GeometrySnap`?**
  _High betweenness centrality (0.092) - this node is a cross-community bridge._
- **What connects `Overlay`, `Left`, `Top` to the rest of the system?**
  _397 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09267793138760881 - nodes in this community are weakly interconnected._
- **Why does `WorkerId` connect `WorkerId` to `TasTelemetry`, `dev_proto.rs`, `guard_orchestrator_tests.rs`, `minigames.rs`, `WorkerId`, `engine.rs`?**
  _High betweenness centrality (0.021) - this node is a cross-community bridge._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05612694681163679 - nodes in this community are weakly interconnected._
- **Why does `ReachabilityTable` connect `ReachabilityTable` to `vertical_recovery.rs`, `wfs3_navmesh_bench.rs`, `IndoorNavMesh`, `indoor_navmesh_router_tests.rs`, `DynamicObstacle`, `ParkourLinkSpec`, `ReachabilityTable`, `bake_tile_polymesh_with_solids`, `build_static_overlay_buffers`, `arrival.rs`, `pipeline.rs`?**
  _High betweenness centrality (0.018) - this node is a cross-community bridge._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
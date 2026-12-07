# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 160 files · ~312,065 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 1 file(s) not represented in the graph (top: .ico 1)

## Summary
- 4599 nodes · 11397 edges · 181 communities (161 shown, 20 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 578 edges (avg confidence: 0.82)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `0c84af24`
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
- ReachCombo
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
- pipeline.rs
- sys_x11_linux.rs
- make_base_input
- warframe-tas/src/main.rs
- session_hazards.rs
- InputRequest
- Snapshot
- TabViews.tsx
- adapters.rs
- abilities.rs
- Warframe Tools
- indoor_navmesh_router_tests.rs
- IndoorNavMesh
- vitals.rs
- devDependencies
- live.rs
- nav_v2_vertical_recovery_tests.rs
- GoalRouter
- AgentState
- modal_worker.rs
- compilerOptions
- PolicyAdapter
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
- MovementProfile
- executor.rs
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
- TileCoord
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
- EeLogSession
- TileCoord
- WorldBarrierWorker
- wf_recast_shim.cpp
- SCurveCameraArbiter
- director_tests.rs
- ui_vision.rs
- PhysicsModel
- extract_hud_waypoint_with_mem
- physx.rs
- GeometrySnap
- PredictiveInputArbiter
- wfs3_navmesh_bench.rs
- minigames.rs
- CarryItemKind
- TasAction
- ocr_worker.py
- TaskAtomKind
- capture.rs
- TasTelemetry
- Kind
- test_sig_scanner.py
- types.rs
- Rust overlay
- ExportTests
- push_line
- execute_run
- Навигация и маршрут на миникарте
- entity_dump.py
- wf_spatial/src/physics.rs
- evaluate_live_mission
- serialize
- ProcessDiscoveryTests
- triage-labels.md
- sys_proc_linux.rs
- .read_dynamic_near
- ReplaySession
- eelog.rs
- nav_v2_world_tests.rs
- WfTilePolyMesh
- reachability_tests.rs
- navmesh_overlay.rs
- String
- V
- WfQueryFilter
- arbiter.rs
- Issue tracker: GitHub
- wf_recast_shim.h
- SceneDump
- sense_capabilities_with_suit
- game_window
- WfOffMeshLink
- LandscapeConfig
- reachability.rs
- WfSolidBox
- Domain Docs
- HudWaypointKind
- tick
- ModalVisionWorker
- FakeProcess
- MockBackend
- WfBakeConfig
- TerrainSkyRouter
- DirectorObservation
- draw_dynamic_target_labels
- CapabilitySnapshot
- .with_backend
- SkillState
- ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)
- eval_single
- nav_v2_adapters_tests.rs
- GlRenderer
- ModalAction
- landscape/mod.rs
- TasPhysics
- Mesh
- read_visual_static
- HeightMapGrid
- LandscapeZone
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- InteractiveMarkerKind
- Item
- HackFaction
- VehicleKind
- recast_ffi_tests.rs
- Viewport3DState
- HackMode
- WfBorderEdge
- save_default_tas_toml
- DynamicTargetKind
- ReachabilityCapabilities
- AStarNode
- LandscapeLocomotion

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 185 edges
2. `DynamicObstacle` - 56 edges
3. `V` - 53 edges
4. `DecisionFrame` - 53 edges
5. `Local3DPath` - 51 edges
6. `ReachabilityTable` - 48 edges
7. `TasAction` - 46 edges
8. `IndoorNavMesh` - 44 edges
9. `SkillContext` - 44 edges
10. `SkillDirective` - 44 edges

## Surprising Connections (you probably didn't know these)
- `План внедрения` --references--> `Process`  [INFERRED]
  docs/adr/0029-cross-platform-linux-wayland-kde.md → tools/dumper/wfmem.py
- `Decision` --references--> `LocomotionPolicy`  [INFERRED]
  docs/adr/0028-clean-slate-4-layer-navigation.md → apps/wf-overlay/src/types.ts
- `1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`)` --references--> `LocomotionStateDto`  [INFERRED]
  ARCHITECTURE.md → apps/wf-overlay/src/types.ts
- `4.2. Протяжка через протокол и конфиг (минимальный дифф)` --references--> `OverlaySnapshot`  [INFERRED]
  docs/research/node-variant-vision-overlay.md → apps/wf-overlay/src/types.ts
- `4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4)` --references--> `LocomotionPolicy`  [INFERRED]
  GLOSSARY.md → apps/wf-overlay/src/types.ts

## Import Cycles
- 1-file cycle: `apps/warframe-tas/src/main.rs -> apps/warframe-tas/src/main.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`
- 2-file cycle: `crates/wf_proto/src/contracts.rs -> crates/wf_proto/src/lib.rs -> crates/wf_proto/src/contracts.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/entity_predicates.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/entity_predicates.rs`
- 2-file cycle: `crates/wf_proto/src/dev_proto.rs -> crates/wf_proto/src/lib.rs -> crates/wf_proto/src/dev_proto.rs`
- 2-file cycle: `apps/wf-dev/src/replay_cmd.rs -> apps/wf-dev/src/replay_geo.rs -> apps/wf-dev/src/replay_cmd.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/barriers.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/barriers.rs`
- 2-file cycle: `crates/wf_autopilot/src/abilities.rs -> crates/wf_autopilot/src/physics.rs -> crates/wf_autopilot/src/abilities.rs`
- 2-file cycle: `crates/wf_autopilot/src/guards/mod.rs -> crates/wf_autopilot/src/guards/safety.rs -> crates/wf_autopilot/src/guards/mod.rs`
- 2-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/lib.rs`
- 2-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/lib.rs`
- 2-file cycle: `crates/wf_proto/src/lib.rs -> crates/wf_proto/src/workers.rs -> crates/wf_proto/src/lib.rs`
- 2-file cycle: `apps/wf-dev/src/live.rs -> apps/wf-dev/src/main.rs -> apps/wf-dev/src/live.rs`
- 3-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/geometry_audit.rs`

## Communities (181 total, 20 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.09
Nodes (48): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+40 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.06
Nodes (46): ActiveClimb, ActiveDrop, ActiveStaticRecovery, CLIMB_APPROACH_TIMEOUT_S, CLIMB_ENGAGE_DIST_M, CLIMB_LAUNCH_PAD_TOL_M, CLIMB_MAX_MISSES, compute_wall_separation_dir_xz() (+38 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.06
Nodes (43): BallisticProfileDto, CameraArbiterDto, cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), CtrlRequest, DEFAULT_PORT, DumpRequest, DumpResponse, DynamicObstacleDto (+35 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.10
Nodes (13): apply_overlay_mode(), daemon_port_defaults_and_validates(), DEFAULT_DAEMON_PORT, get_daemon_port(), HUD_SIZE, MAIN_WINDOW_LABEL, MODE_CHANGED_EVENT, ModeChangedPayload (+5 more)

### Community 5 - "replay.rs"
Cohesion: 0.07
Nodes (44): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+36 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (31): normalizeStateResponse(), LocomotionTab(), selectFrameSourceMode(), selectManualFrame(), toggleFrameAbility(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot() (+23 more)

### Community 7 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 8 - "replay_inspector.rs"
Cohesion: 0.16
Nodes (20): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+12 more)

### Community 9 - "Process"
Cohesion: 0.20
Nodes (21): build_frame(), build_frame_with(), Capture, capture(), capture_with(), Entry, Frame, header() (+13 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.10
Nodes (33): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), CEILING_RAY_FLOOR_EPS_M, CEILING_RAY_TOP_M (+25 more)

### Community 11 - "KeySequencer"
Cohesion: 0.16
Nodes (5): KeySequencer, .MAX_FRAME_DT_MS, .MAX_PHASE_MS, .MIN_FRAME_DT_MS, .MIN_PHASE_MS

### Community 12 - "ReachCombo"
Cohesion: 0.22
Nodes (12): fill_interior_gaps(), ReachCombo, BjAirRoll, BjDoubleJump, BjDoubleJumpAirRoll, BulletJump, Flight3D, None (+4 more)

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.15
Nodes (26): ACTIVE_FLAG, classify_waypoint_kind(), contains_ci(), dist_sq(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), FLAGS_OFFSET, HudDoorwayWaypoint (+18 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.08
Nodes (17): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+9 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 16 - "launcher_worker.rs"
Cohesion: 0.10
Nodes (26): classify_post_node_click_retries_rollover_and_picks_mission_variant(), box_at(), classify_post_node_click(), classify_post_node_click_handles_confirm_retry_and_launched(), classify_post_node_click_picks_normal_row_over_fissure_nightmare_kuva_alert_sortie(), CONFIRM_LABELS, COUNTDOWN_LABELS, DEFAULT_MAX_STEPS (+18 more)

### Community 17 - "contracts.rs"
Cohesion: 0.09
Nodes (22): FastPose, FrameAbilityToggles, FrameKind, Gauss, Generic, Nova, Saryn, Titania (+14 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.11
Nodes (14): CREATE_NO_WINDOW, OCR_ENGINE_NAME, OCR_WORKER_SCRIPT, OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, scan_fails_after_single_restart_if_worker_keeps_exiting() (+6 more)

### Community 19 - "ffi.rs"
Cohesion: 0.11
Nodes (27): DetourNavMesh, link_cost_trampoline(), wf_bake_tile(), wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys() (+19 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (42): http_removed_map_and_tiles_return_404_and_pure_3d_endpoints_succeed(), build_nav_v2_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), CLOSE_BLOCK_CLEARANCE_M, collect_combat_candidates(), collect_dynamic_targets(), directive_slot() (+34 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "wf_autopilot/src/lib.rs"
Cohesion: 0.07
Nodes (46): map_weapon_state(), compute_ground_wasd(), SCAN_CTRL, CombatAction, Melee, None, Shoot, CombatCandidate (+38 more)

### Community 23 - "pipeline.rs"
Cohesion: 0.07
Nodes (15): GOAL_CHANGED_DIST_M, SCAN_ARCHWING_LAUNCHER, SCAN_KDRIVE_LAUNCHER, ArrivalTargetKind, Console, ExtractionPad, InteractX, PressurePlate (+7 more)

### Community 24 - "sys_x11_linux.rs"
Cohesion: 0.08
Nodes (29): active_window_pid(), alive(), Candidate, client_rect(), dead(), find_game_window(), is_viewable(), prop_u32() (+21 more)

### Community 25 - "make_base_input"
Cohesion: 0.20
Nodes (13): PredictiveArbiterInput<'static>, matrix_from_yaw_pitch(), SCAN_SHIFT, SCAN_SPACE, build_corner_into_straight_corridor(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter(), end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link() (+5 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.08
Nodes (23): cli_arg_value(), CloseHandle(), CreateMutexW(), D3DKMTSetProcessSchedulingPriorityClass(), ERROR_ALREADY_EXISTS, GetAsyncKeyState(), GetCurrentProcess(), GetLastError() (+15 more)

### Community 27 - "session_hazards.rs"
Cohesion: 0.07
Nodes (31): DOOR_APPROACH_RANGE_M, DOOR_MATCH_RADIUS_M, DOOR_OPEN_MOVE_M, DOOR_STUCK_TIMEOUT_S, DOOR_TRACK_STALE_S, DoorApproachTrack, HazardDetector, HazardTickInput (+23 more)

### Community 28 - "InputRequest"
Cohesion: 0.40
Nodes (5): InputRequest, Click, Key, Move, Type

### Community 29 - "Snapshot"
Cohesion: 0.14
Nodes (13): classify_hitproxy_weakpoint_multiplier(), hitproxy_classifier_filters_generic_and_ranks_weakspots(), is_selected(), label(), Object, Rarity, Common, Rare (+5 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (37): ControlPanel(), isWeb(), renderActiveTab(), renderPrimaryActions(), showLabels(), FLAT_TABS, NAV_GROUPS, NavGroupDef (+29 more)

### Community 31 - "adapters.rs"
Cohesion: 0.05
Nodes (34): FLIGHT_BOOST_MIN_CHORD_M, FLIGHT_LOS_SCAN_M, FLIGHT_STANDARD_CAPSULE_R_M, FLIGHT_TITANIA_CAPSULE_R_M, FLIGHT_WALL_REPULSION_CLR_M, GAUSS_RUSH_MIN_STRAIGHT_M, LANDSCAPE_DOORWAY_WIDTH_M, LANDSCAPE_GOAL_REACHED_M (+26 more)

### Community 32 - "abilities.rs"
Cohesion: 0.09
Nodes (14): AbilityBuildParams, clear_los_range_m(), should_cancel_gauss_rush(), step_archwing_6dof(), step_kdrive_turn(), wrap_pi(), norm2(), norm3() (+6 more)

### Community 33 - "Warframe Tools"
Cohesion: 0.08
Nodes (28): FrameAbilityToggles, FrameSourceMode, HackMode, LocomotionPolicy, LocomotionStateDto, StateResponse, 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko` (+20 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.12
Nodes (32): guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), audit_corridor_clips(), plan_indoor_corridor(), mark_respawn_pits(), plan_indoor_navmesh(), plan_indoor_navmesh_with_pricer(), clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata() (+24 more)

### Community 35 - "IndoorNavMesh"
Cohesion: 0.09
Nodes (10): FUNNEL_MAX_INWARD_PULL_M, FUNNEL_PORTAL_PULL_RATIO, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, LinkMap, PenaltyMap, U32FastHasher (+2 more)

### Community 37 - "vitals.rs"
Cohesion: 0.08
Nodes (38): LIVE_VITALS, LIVE_WEAPON, build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_i32_and_f32_roundtrip_and_reject_bad_shadow(), decode_enc_u16(), decode_enc_u16_matches_live_paris_probe() (+30 more)

### Community 38 - "devDependencies"
Cohesion: 0.07
Nodes (32): dependencies, solid-js@^1.9.5, @tauri-apps/api@^2.5.0, devDependencies, jsdom@^26.1.0, @solidjs/testing-library@^0.8.10, tailwindcss@^4.1.4, @tailwindcss/vite@^4.1.4 (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (61): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), run_elapsed(), runs_log_file(), abort_to_orbiter() (+53 more)

### Community 40 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.21
Nodes (18): guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing(), hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route(), hazard_recovery_exits_updraft_column_with_single_lateral_air_roll_and_zero_vertical_oscillation(), hazard_recovery_static_pin_exempts_stop_goal_interact_and_opening_door_under_1_2s() (+10 more)

### Community 41 - "GoalRouter"
Cohesion: 0.07
Nodes (27): CorridorRebuildEvent, GoalChanged, HazardIntersected, Initial, OffCorridor, direct_fallback_path(), GOAL_ON_CORRIDOR_XZ_M, GOAL_ON_CORRIDOR_Y_M (+19 more)

### Community 42 - "AgentState"
Cohesion: 0.08
Nodes (17): StepResult, AgentState, MoveMode, Flight3D, OperatorSling, ParkourAir, ParkourGround, SpeedSprint (+9 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.08
Nodes (39): capture_client_roi(), NormRect, .FULL, RgbaFrame, DEFAULT_POLL_HZ, EndlessVoteResolution, evaluate_modal_frame(), FALLBACK_CONTINUE_VH (+31 more)

### Community 44 - "compilerOptions"
Cohesion: 0.12
Nodes (15): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+7 more)

### Community 45 - "PolicyAdapter"
Cohesion: 0.14
Nodes (13): AbilityTrigger, any_frame_ability_allowed(), norm3_or(), PolicyAdapter, PolicyAdapterInput, PolicySkillExtension, PolicySkillExtension<'a, 'b>, SkillContext (+5 more)

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 47 - "Iso"
Cohesion: 0.26
Nodes (17): triangulate_region(), Iso, assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform() (+9 more)

### Community 48 - "async_writer.rs"
Cohesion: 0.06
Nodes (22): async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, DEFAULT_CTRL_CAPACITY, DEFAULT_FRAME_CAPACITY, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+14 more)

### Community 49 - "reader.rs"
Cohesion: 0.06
Nodes (47): Name, ACTIVE_FLAG, blocks_movement(), camera_axes(), CAMERA_VTABLE_RVA, categories(), client_rect(), ClientToScreen() (+39 more)

### Community 50 - "WorkerId"
Cohesion: 0.05
Nodes (29): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker, GrineerSolverWorker, NarmerSolverWorker, WorkerId, Archwing (+21 more)

### Community 51 - "input_lease.rs"
Cohesion: 0.08
Nodes (11): RecordingBackend, InputBackend, KeyIn, MouseIn, PlatformInputBackend, RawIn, RawInData, SendInput() (+3 more)

### Community 52 - "build_static_overlay_buffers"
Cohesion: 0.17
Nodes (12): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), build_static_overlay_buffers(), NavMeshOverlaySettings, NavMeshOverlayState, NavMeshOverlayStats (+4 more)

### Community 53 - "ReachabilityTable"
Cohesion: 0.06
Nodes (53): pricer_without_wall_hop(), IndoorCorridorQuery, aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), DEDUP_RADIUS_M (+45 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.13
Nodes (16): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, Json, Toml, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), LOCOMOTION_KEYS (+8 more)

### Community 55 - "arrival.rs"
Cohesion: 0.06
Nodes (35): AIR_HARD_LANDING_VY_M_S, AIR_HOT_SPEED_M_S, ARRIVAL_ENGAGE_DIST_XZ_M, ARRIVAL_MAX_DY_M, ArrivalDecision, ArrivalInput, BRAKE_DECEL_M_S2, COMBAT_STANDOFF_ADVANCE_RELEASE_M (+27 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.07
Nodes (19): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), corpus_oob_mask(), default_corpus_hex_centers(), is_corpus_single_component(), is_corpus_solved(), rotate_hex_mask_cw(), scancode_for_key_name(), solve_corpus_board() (+11 more)

### Community 58 - "MovementProfile"
Cohesion: 0.09
Nodes (18): DesyncCorrection, ExitFlightForInteract, None, ResetToParkourAir, DesyncObserver, .ENERGY_STALL_MS, .GRAVITY_DESYNC_MS, .GRAVITY_FALL_VY_M_S (+10 more)

### Community 59 - "executor.rs"
Cohesion: 0.07
Nodes (56): polyline_turn_angle_xz(), resolve_stop_dist(), AheadWindow, angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), DOORWAY_LINTEL_DEFAULT_H_M, DOORWAY_WIDTH_M (+48 more)

### Community 60 - "App.tsx"
Cohesion: 0.11
Nodes (38): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+30 more)

### Community 61 - "replay_cmd.rs"
Cohesion: 0.12
Nodes (25): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+17 more)

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.07
Nodes (20): ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences, Considered Options, ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam, Consequences, Considered Options, ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment), Consequences (+12 more)

### Community 64 - "capability_reader.rs"
Cohesion: 0.09
Nodes (16): ARCHWING_MOUNT_RADIUS_M, cap_cell(), CARRYABLE_ATTACH_RADIUS_M, classifies_interactive_markers_and_publishes_global_snapshot(), FRAME_SARYN, InteractiveMarker, latest_capabilities(), LATEST_CAPABILITIES (+8 more)

### Community 65 - "SensedEntity"
Cohesion: 0.15
Nodes (22): is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_objective(), is_endless_hold_zone() (+14 more)

### Community 66 - "default.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 67 - "Geometry"
Cohesion: 0.08
Nodes (46): flight_capsule_clear(), lift_floor_waypoint_for_flight(), sweep_corridor_forward(), detect_approach_curb(), horizontal_wall_blocked(), ray_blocked(), detect_curb_step(), predicts_air_wall_hit() (+38 more)

### Community 68 - "guard_orchestrator_tests.rs"
Cohesion: 0.05
Nodes (27): GuardContext, GuardOrchestrator, .TIER_ORDER, GuardWorker, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard (+19 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.22
Nodes (8): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), read_linked_effect_pos(), _read_u32(), _read_u64(), _read_vec3()

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (7): _longest_anchor(), parse_pattern(), parse_pe_sections(), resolve_rip_rva(), scan_pattern(), scan_rvas(), to_cs2_offsets()

### Community 73 - "TileCoord"
Cohesion: 0.16
Nodes (14): bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), flatten_soup(), RawTileData, TilePolyMesh, wf_free_tile_data(), wf_free_tile_polymesh() (+6 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.25
Nodes (16): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_high_speed_wall_slam_even_with_air_jump_remaining(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor(), curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall() (+8 more)

### Community 75 - "triangulate.rs"
Cohesion: 0.23
Nodes (33): wf_bake_tile_polymesh(), append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere() (+25 more)

### Community 76 - "dev_api.rs"
Cohesion: 0.06
Nodes (46): global_input_lease(), append_ocr_log(), audit_route_3d(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_summary() (+38 more)

### Community 77 - "DecisionFrame"
Cohesion: 0.17
Nodes (23): add3(), append_dynamic_obstacles(), append_player_geometry(), append_ribbon_segment(), append_world_dynamic_obstacles(), compute_camera_vp(), cross3(), desired_follow_geometry() (+15 more)

### Community 78 - "wf-replay/src/main.rs"
Cohesion: 0.12
Nodes (7): apply_theme(), inspected_key(), InspectedKey, main(), ReplayApp, sync_layer_visibility(), sync_layer_visibility_syncs_dynamic_obstacles_and_3d()

### Community 79 - "EeLogParser"
Cohesion: 0.11
Nodes (17): EeLogEvent, BountyStageChanged, EndlessRotationPrompt, MissionControlReady, MissionOutcome, WaveOrRoundCompleted, EeLogParser, intro_cinematic_retries_skip_with_space_until_stop_or_control_ready() (+9 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.06
Nodes (32): append_deviation_geometry(), build_level_buffers(), camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), CAMERA_WALL_MARGIN, CAMERA_WHISKER_RADIUS, ceiling_cut_filters_geometry_above_player_plus_height(), compute_camera_vp_handles_all_three_modes(), DEFAULT_FOLLOW_DIST (+24 more)

### Community 81 - "director/mod.rs"
Cohesion: 0.10
Nodes (22): BOUNTY_CONFIRM_NORM, bounty_tier_slot_norm(), CAPTURE_TO_EXTERMINATE_FALLBACK_S, chase_atom(), DirectorConfig, DirectorDecision, HACK_CENTER_NORM, HACK_CIPHER_BTN_NORM (+14 more)

### Community 82 - "Process"
Cohesion: 0.27
Nodes (4): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process

### Community 83 - "PxPerRadCalibrator"
Cohesion: 0.25
Nodes (6): PxPerRadCalibrator, .MAX_OBS_RAD, .MAX_PX_PER_RAD, .MIN_OBS_RAD, .MIN_PX_PER_RAD, .MIN_SENT_PX

### Community 85 - "InputLeaseOwner"
Cohesion: 0.14
Nodes (10): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<B>, InputLeaseOwner, CinematicSkip, DevApiOrLauncher, FocusGuard, Gameplay, None (+2 more)

### Community 86 - "EeLogSession"
Cohesion: 0.27
Nodes (5): EeLogSession, session_full_mission_flow_handles_flush_lag_pause_self_heal_and_extraction(), session_unfocused_defers_dispatch_without_losing_skip_key(), SkipAction, start()

### Community 87 - "TileCoord"
Cohesion: 0.05
Nodes (29): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, IndoorNavMeshDriver, BatchMockDriver, BatchSnapshot, drop_shuts_down_cleanly_while_idle_and_while_baking(), empty_geom() (+21 more)

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.14
Nodes (4): ElevatorRide, WorldBarrierWorker, MissionDirector, RespawnPit

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.10
Nodes (15): WfNavMesh, WfNavMeshQuery, wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path() (+7 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.12
Nodes (14): blocking_orokin_pressure_plate_routes_walk_over_and_cools_down_while_ignoring_side_traps(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), endless_vote_modal_clicks_battle_until_target_rotations_then_extract(), ent(), mid_mission_lotus_capture_to_exterminate_and_lockdown_reset_stop_gates_preserving_session_pits(), mobile_defense_and_carryables_pick_up_datamass_before_console_and_defend(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue() (+6 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.15
Nodes (17): edit_distance(), find_ui_label(), fold_homoglyph(), KNOWN_NODE_PLANETS, normalize_ui_token(), OcrTextBox, paint_disc_vh(), paint_segment_vh() (+9 more)

### Community 93 - "PhysicsModel"
Cohesion: 0.25
Nodes (6): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel

### Community 94 - "extract_hud_waypoint_with_mem"
Cohesion: 0.42
Nodes (7): dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem, hier(), marker_doorway_0x6a8_persists_extraction_and_ignores_new_extraction_head_pos(), missing_or_inactive_markers_return_none(), valid_active_marker_and_linked_effect_pos_extracted()

### Community 95 - "physx.rs"
Cohesion: 0.09
Nodes (22): CELL, classify_dynamic_box(), DYN_MIN_EXTENT, DYN_MOVEMENT_BITS, dynamic_obstacle_filter_keeps_void_barriers_and_doors_while_excluding_npcs_and_view_meshes(), FLAG_TRIGGER, ID, is_dynamic_obstacle() (+14 more)

### Community 96 - "GeometrySnap"
Cohesion: 0.13
Nodes (13): capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), geometry_from_shapes_handles_extreme_and_non_finite_bounds(), GeometrySnap, GeomSnap, Box, Capsule, Convex, Height (+5 more)

### Community 97 - "PredictiveInputArbiter"
Cohesion: 0.11
Nodes (13): FlatInputOwner, CombatAim, Interact, Locomotion, Minigame, UiModal, nonzero_dir3(), PredictiveArbiterInput (+5 more)

### Community 98 - "wfs3_navmesh_bench.rs"
Cohesion: 0.19
Nodes (13): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+5 more)

### Community 99 - "minigames.rs"
Cohesion: 0.08
Nodes (35): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), render_synthetic_grineer_frame(), angular_diff_rad(), CIPHER_FALLBACK_TIMEOUT_S, CONSOLE_SOLVER_TIMEOUT_S, CORPUS_HEX_PITCH_H, CORPUS_INTERNAL_EDGES, CorpusClick (+27 more)

### Community 100 - "CarryItemKind"
Cohesion: 0.29
Nodes (6): CarryItemKind, Amphora, CoolantCanister, DataMass, PowerCell, VoidKey

### Community 101 - "TasAction"
Cohesion: 0.09
Nodes (19): is_impulse_aligned(), TasAction, AbilityCast, AimGlide, AirRoll, BrakeDoubleJump, BulletJump, DoubleJump (+11 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.12
Nodes (14): _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr(), _probe_active_provider() (+6 more)

### Community 103 - "TaskAtomKind"
Cohesion: 0.18
Nodes (10): TaskAtomKind, CarryToSocket, ChaseKill, EmergencyUnblock, ExploreBountyStage, Extract, HoldOrClearZone, InteractObjective (+2 more)

### Community 105 - "capture.rs"
Cohesion: 0.06
Nodes (37): bgra_to_rgba(), BI_RGB, BitBlt(), bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region() (+29 more)

### Community 106 - "TasTelemetry"
Cohesion: 0.10
Nodes (19): ARBITER_TEL, resolve_nav_v2_worker_and_family(), TasTelemetry, ArbiterTelemetry, CameraOwner, CombatFreeFrame, Idle, MovementImpulse (+11 more)

### Community 107 - "Kind"
Cohesion: 0.16
Nodes (12): kind_name(), info(), Kind, Box, Capsule, Convex, HeightField, Mesh (+4 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.13
Nodes (8): classes_from_snapshot(), code(), export(), rust_offsets_code(), _build_synthetic_pe(), _pack_rip_disp32(), SigScannerTests, place()

### Community 109 - "types.rs"
Cohesion: 0.13
Nodes (11): AREA_HAZARD, AREA_LOW_CEIL, AREA_PIT, AREA_WALKABLE, DynamicCostBox, LinkCostFn, NavMeshDebugSnapshot, NavMeshPoly (+3 more)

### Community 112 - "push_line"
Cohesion: 0.16
Nodes (22): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_dynamic_targets(), append_dynamic_targets_emits_geometry_for_npcs_and_combat_target(), append_inspected_highlight(), append_interactive_barriers() (+14 more)

### Community 113 - "execute_run"
Cohesion: 0.09
Nodes (14): active(), apply_ctrl(), build_trace_report(), execute_reload(), execute_run(), clear_trace(), current_or_last_replay_id(), is_active() (+6 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.23
Nodes (14): _active_rvas(), capture(), find_warframe_pid(), header(), main(), names(), ProcessEntry32W, qword() (+6 more)

### Community 116 - "wf_spatial/src/physics.rs"
Cohesion: 0.11
Nodes (19): AIR, DT, FLAT, Floor, K_1, K_5, K_A, K_CTRL (+11 more)

### Community 117 - "evaluate_live_mission"
Cohesion: 0.12
Nodes (11): configured_port(), ALL_PROFILES, CONFIG, evaluate_live_mission(), infer_carry_kind(), LiveMissionEval, parse_profile(), PlannerDirective (+3 more)

### Community 118 - "serialize"
Cohesion: 0.08
Nodes (21): ReplayHotspot, aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), RootCauseEvidence, RootCauseKind, AttachGap, CameraInstability, CombatAimStall (+13 more)

### Community 121 - "sys_proc_linux.rs"
Cohesion: 0.19
Nodes (9): MapEntry, MAPS, maps_pick_lowest_exact_basename_ignoring_case_and_decoys(), parse_maps(), Proc, R, reads_own_memory_and_reports_failures(), size_of_image() (+1 more)

### Community 122 - ".read_dynamic_near"
Cohesion: 0.32
Nodes (9): actor_array(), actors(), Memory, MeshCache, np_physics(), Rd, Rd<'_, M>, read_actor() (+1 more)

### Community 124 - "eelog.rs"
Cohesion: 0.11
Nodes (21): arm(), ARMED_WINDOW, cinematic_skip_routes_through_input_lease_and_respects_priority(), CINEMATIC_SKIP_TTL, dispatch_cinematic_skip_key(), eelog_reopen_detects_file_replacement_even_when_new_file_is_larger(), EeLogState, finish_since() (+13 more)

### Community 125 - "nav_v2_world_tests.rs"
Cohesion: 0.07
Nodes (16): TelemetrySanitizer, .MAX_CAM_DT_S, .MAX_LIVE_CLEARANCE_M, .MIN_CAM_DT_S, build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected() (+8 more)

### Community 127 - "WfTilePolyMesh"
Cohesion: 0.09
Nodes (17): WfTilePolyMesh, RcGuard, chf, cset, dmesh, pmesh, solid, wf_free_tile_polymesh() (+9 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.12
Nodes (4): DY_MAX, best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 129 - "navmesh_overlay.rs"
Cohesion: 0.17
Nodes (8): AB_ROUTE_Y_OFFSET, BakedPayload, BakerHandle, BORDER_Y_OFFSET, IMMEDIATE_PRIORITY_RADIUS_M, POLY_Y_OFFSET, spawn_background_baker(), tile_dist_xz()

### Community 130 - "String"
Cohesion: 0.11
Nodes (18): append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint(), dynamic_targets_delta_roundtrip_and_clear(), load_rejects_legacy_single_wfscene_file_and_supports_seek_and_events_in_wfs3_run(), now_unix_ms() (+10 more)

### Community 131 - "V"
Cohesion: 0.17
Nodes (21): xform_shape_point(), add(), cell(), conj(), cross(), dot(), inv_dir(), mesh_bvh_finds_the_same_hits_as_brute_force() (+13 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.12
Nodes (12): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+4 more)

### Community 133 - "arbiter.rs"
Cohesion: 0.09
Nodes (31): CursorModeStepOutput, DEFAULT_MAX_ACCEL_RAD_S2, DEFAULT_PRE_ALIGN_CONE_RAD, HARD_MAX_ACCEL_RAD_S2, SCurveStepOutput, CALIB_SETTLE_MS, IDLE_DEADZONE_RAD, LIVE_MAX_PX_PER_RAD (+23 more)

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.08
Nodes (24): WfNavMesh, WfNavMeshQuery, WfTilePolyMesh, WfCorridorPortal, area, is_offmesh_link, left, link_user_id (+16 more)

### Community 136 - "SceneDump"
Cohesion: 0.22
Nodes (7): binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), SCENE_MAGIC, SceneDump, SceneMeta, SceneMetaOwned, wfs3_loader_rejects_legacy_wfs2_json_and_garbage(), InteractiveBarrier

### Community 137 - "sense_capabilities_with_suit"
Cohesion: 0.30
Nodes (14): classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), dist3(), hierarchy_matches_any(), is_archwing_entity(), is_capability_or_marker_class() (+6 more)

### Community 138 - "game_window"
Cohesion: 0.12
Nodes (16): all_types(), CloseHandle(), CreateToolhelp32Snapshot(), EnumWindows(), game_window(), IsIconic(), IsWindow(), live_dynamic_masks() (+8 more)

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "LandscapeConfig"
Cohesion: 0.20
Nodes (7): build_synthetic_4km_landscape(), inv_scale_point(), LandscapeConfig, LandscapeGeometryBuilder, SyntheticLandscape, terrain_sky_router_routes_3_2km_across_140m_ridge_and_avoids_cliffs_and_deep_lake(), topology_classifier_distinguishes_heightfield_and_open_span_from_indoor_clusters()

### Community 141 - "reachability.rs"
Cohesion: 0.14
Nodes (12): DXZ_COLS, DXZ_MAX, DY_MIN, DY_ROWS, GRID_STEP, MAX_PITCH_RAD, MAX_STEPS, PITCH_COUNT (+4 more)

### Community 142 - "WfSolidBox"
Cohesion: 0.14
Nodes (18): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_polymesh_build_tile_data(), WfSolidBox, aabb_hi, aabb_lo (+10 more)

### Community 143 - "Domain Docs"
Cohesion: 0.40
Nodes (4): Before exploring, read these, Domain Docs, Layout, Vocabulary and ADR alignment

### Community 144 - "HudWaypointKind"
Cohesion: 0.22
Nodes (10): latest_hud_waypoint(), latest_hud_waypoint_telemetry(), publishes_and_clears_live_hud_waypoint(), HudWaypointKind, Doorway, Extraction, Objective, Unknown (+2 more)

### Community 145 - "tick"
Cohesion: 0.23
Nodes (12): project(), rarity(), f32_at(), finite(), PHYSX_TARGET, publish(), refresh_geometry(), Registry (+4 more)

### Community 146 - "ModalVisionWorker"
Cohesion: 0.22
Nodes (5): modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionWorker, wait_until()

### Community 148 - "MockBackend"
Cohesion: 0.22
Nodes (7): MockBackend, MockEvent, CursorPos, Key, MouseBtn, MouseRel, Unicode

### Community 149 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 151 - "DirectorObservation"
Cohesion: 0.30
Nodes (9): BarrierAction, BarrierEvaluation, is_blocking_pressure_plate(), is_destructible_grate(), is_elevator_panel(), is_force_hazard(), is_nearby_console_control(), DirectorObservation (+1 more)

### Community 152 - "draw_dynamic_target_labels"
Cohesion: 0.36
Nodes (4): draw_3d_hud_overlay(), draw_dynamic_target_labels(), dynamic_target_color(), project_to_screen()

### Community 153 - "CapabilitySnapshot"
Cohesion: 0.24
Nodes (9): PolicyAdapterInput<'a>, classifies_all_six_warframes_and_generic_fallback(), default_capability_snapshot(), detects_carryable_attachment_and_nullifier_bubble_proximity(), obj(), sense_capabilities_from_objects(), sense_capabilities_from_snapshot(), senses_archwing_kdrive_and_operator_vehicles() (+1 more)

### Community 154 - ".with_backend"
Cohesion: 0.33
Nodes (3): InputLeaseManager<PlatformInputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), ttl_expiry_releases_all_and_frees_lease()

### Community 155 - "SkillState"
Cohesion: 0.13
Nodes (10): SkillState, AirChain, CornerSlideRoll, FlightFollow, GuidedClimb, GuidedDrop, HazardRecovery, ParkourLaunch (+2 more)

### Community 156 - "ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)"
Cohesion: 0.18
Nodes (10): ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton), Consequences, Considered Options, Context, Decision, Критерии проверки каждой фазы, План внедрения, Правила для кода (действуют с Фазы 1) (+2 more)

### Community 157 - "eval_single"
Cohesion: 0.17
Nodes (13): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), extraction_pad_sweeps_after_3s_motionless_hold(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals(), ignores_targets_on_different_floor_or_outside_engage_range() (+5 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.08
Nodes (22): FlightFollowCorridor, FlightFollowDecision, FlightKind, Archwing, Sharkwing, Titania, Wukong, all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled() (+14 more)

### Community 160 - "ModalAction"
Cohesion: 0.22
Nodes (9): ModalAction, CipherBlocked, ConfirmBounty, ManualHackSolve, None, PressCipherHotkey, SelectBountyTier, VoteBattle (+1 more)

### Community 161 - "landscape/mod.rs"
Cohesion: 0.11
Nodes (17): CELL_DEEP_WATER, CELL_HAS_GROUND, CELL_HOLE, CELL_TALL_OBSTACLE, detect_world_topology(), GroundTrack, has_terrain_heightfield(), lookahead_along_polyline() (+9 more)

### Community 163 - "Mesh"
Cohesion: 0.18
Nodes (10): Geom, Box, Capsule, Convex, Height, Mesh, Sphere, Mesh (+2 more)

### Community 164 - "read_visual_static"
Cohesion: 0.24
Nodes (5): AVATAR_TRACKER, AvatarTracker, capture_visual_static(), read_visual_static(), VISUAL_MESH_CACHE

### Community 165 - "HeightMapGrid"
Cohesion: 0.21
Nodes (5): cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), find_forward_cave_portal(), HeightMapGrid, nominal_surface_y(), overhead_ceiling_clearance()

### Community 166 - "LandscapeZone"
Cohesion: 0.24
Nodes (5): CaveTransitionDetector, LandscapeZone, CaveEntrance, OpenSky, SubterraneanIndoor

### Community 167 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.40
Nodes (5): 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 168 - "InteractiveMarkerKind"
Cohesion: 0.40
Nodes (5): InteractiveMarkerKind, BountyNpcConversation, CarryablePickup, CipherConsole, ElevatorCallOrSwitch

### Community 169 - "Item"
Cohesion: 0.50
Nodes (4): Item, Err, Obj, Skip

### Community 170 - "HackFaction"
Cohesion: 0.40
Nodes (5): HackFaction, Corpus, Grineer, Narmer, Unknown

### Community 171 - "VehicleKind"
Cohesion: 0.40
Nodes (5): VehicleKind, Archwing, KDrive, None, Operator

### Community 172 - "recast_ffi_tests.rs"
Cohesion: 0.33
Nodes (7): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 173 - "Viewport3DState"
Cohesion: 0.18
Nodes (9): CameraMode, FirstPerson, Follow, FreeFly, CollisionDisplay, Off, Shaded, Wireframe (+1 more)

### Community 174 - "HackMode"
Cohesion: 0.50
Nodes (4): HackMode, AutoCipherWithFallback, CipherOnly, ManualSolverOnly

### Community 175 - "WfBorderEdge"
Cohesion: 0.40
Nodes (5): WfBorderEdge, a, b, outward_xz, poly_ref

### Community 176 - "save_default_tas_toml"
Cohesion: 0.47
Nodes (4): apply_tune_patch(), build_tune_map(), save_default_tas_toml(), save_locomotion_to_toml()

### Community 177 - "DynamicTargetKind"
Cohesion: 0.29
Nodes (7): DynamicTarget, DynamicTargetKind, CaptureTarget, Destructible, Enemy, Npc, Objective

### Community 180 - "LandscapeLocomotion"
Cohesion: 0.50
Nodes (3): LandscapeLocomotion, SkyFlight, SurfaceTrack

## Knowledge Gaps
- **393 isolated node(s):** `Common`, `Uncommon`, `Rare`, `Unknown`, `Skip` (+388 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1449 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `navmesh_overlay.rs`, `vertical_recovery.rs`, `V`, `LandscapeConfig`, `wf_autopilot/src/lib.rs`, `pipeline.rs`, `TerrainSkyRouter`, `make_base_input`, `eval_single`, `adapters.rs`, `abilities.rs`, `landscape/mod.rs`, `TasPhysics`, `indoor_navmesh_router_tests.rs`, `IndoorNavMesh`, `HeightMapGrid`, `GoalRouter`, `Viewport3DState`, `Iso`, `build_static_overlay_buffers`, `ReachabilityTable`, `arrival.rs`, `executor.rs`, `TileCoord`, `nav_v2_executor_tests.rs`, `triangulate.rs`, `DecisionFrame`, `replay_3d.rs`, `TileCoord`, `physx.rs`, `GeometrySnap`, `wfs3_navmesh_bench.rs`, `Kind`, `.read_dynamic_near`, `nav_v2_world_tests.rs`?**
  _High betweenness centrality (0.079) - this node is a cross-community bridge._
- **What connects `Common`, `Uncommon`, `Rare` to the rest of the system?**
  _393 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09465891062929667 - nodes in this community are weakly interconnected._
- **Why does `WorkerId` connect `WorkerId` to `dev_proto.rs`, `minigames.rs`, `guard_orchestrator_tests.rs`, `TasTelemetry`, `engine.rs`?**
  _High betweenness centrality (0.044) - this node is a cross-community bridge._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.06223358908780904 - nodes in this community are weakly interconnected._
- **Why does `d3()` connect `Geometry` to `vertical_recovery.rs`, `engine.rs`, `wf_autopilot/src/lib.rs`, `pipeline.rs`, `DirectorObservation`, `TerrainSkyRouter`, `make_base_input`, `session_hazards.rs`, `adapters.rs`, `landscape/mod.rs`, `IndoorNavMesh`, `HeightMapGrid`, `GoalRouter`, `ReachabilityTable`, `executor.rs`, `SensedEntity`, `dev_api.rs`, `director/mod.rs`, `wfs3_navmesh_bench.rs`, `types.rs`, `nav_v2_world_tests.rs`?**
  _High betweenness centrality (0.028) - this node is a cross-community bridge._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
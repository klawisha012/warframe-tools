# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 158 files · ~309,890 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 1 file(s) not represented in the graph (top: .ico 1)

## Summary
- 4553 nodes · 11286 edges · 175 communities (155 shown, 20 thin omitted)
- Extraction: 95% EXTRACTED · 5% INFERRED · 0% AMBIGUOUS · INFERRED: 573 edges (avg confidence: 0.81)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `9fd31cf4`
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
- NavV2Pipeline
- SCurveCameraArbiter
- make_base_input
- warframe-tas/src/main.rs
- HazardDetector
- InputRequest
- Snapshot
- TabViews.tsx
- adapters.rs
- abilities.rs
- Warframe Tools
- indoor_navmesh_router_tests.rs
- ArcSlot
- vitals.rs
- devDependencies
- live.rs
- nav_v2_vertical_recovery_tests.rs
- GoalRouter
- tas_core_tests.rs
- modal_worker.rs
- compilerOptions
- PolicyAdapter
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- IndoorNavMeshDriver
- async_writer.rs
- reader.rs
- WorkerId
- input_lease.rs
- navmesh_overlay.rs
- ReachabilityTable
- UnifiedTasConfig
- arrival.rs
- minigames_tests.rs
- FakeMem
- MoveMode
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
- ReplaySender
- nav_v2_executor_tests.rs
- triangulate.rs
- dev_api.rs
- DecisionFrame
- wf-replay/src/main.rs
- SkillContext
- replay_3d.rs
- .evaluate
- Process
- PxPerRadCalibrator
- InputLeaseOwner
- eelog.rs
- navmesh_worker.rs
- WorldBarrierWorker
- wf_recast_shim.cpp
- audit_route_3d
- director_tests.rs
- ui_vision.rs
- PhysicsModel
- session_hazards.rs
- physx.rs
- GeometrySnap
- arbiter.rs
- wfs3_navmesh_bench.rs
- minigames.rs
- CarryItemKind
- TasAction
- ocr_worker.py
- director/mod.rs
- capture.rs
- .new
- Kind
- test_sig_scanner.py
- types.rs
- Rust overlay
- ExportTests
- build_level_buffers
- execute_run
- Навигация и маршрут на миникарте
- entity_dump.py
- wf_spatial/src/physics.rs
- MovementProfile
- serialize
- ProcessDiscoveryTests
- triage-labels.md
- Local3DPath
- .read_dynamic_near
- ReplaySession
- InputBackend
- nav_v2_world_tests.rs
- WfTilePolyMesh
- reachability_tests.rs
- VerticalAndRecoveryController
- String
- V
- WfQueryFilter
- DirectorObservation
- Issue tracker: GitHub
- wf_recast_shim.h
- SceneDump
- sense_capabilities_with_suit
- game_window
- WfOffMeshLink
- TelemetrySanitizer
- reachability.rs
- WfSolidBox
- Domain Docs
- HudWaypointKind
- tick
- RuntimeRvas
- FakeProcess
- IndoorNavMesh
- WfCorridorPortal
- landscape/mod.rs
- FakeMem
- draw_dynamic_target_labels
- CapabilitySnapshot
- Snapshot
- SkillState
- ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)
- eval_single
- nav_v2_adapters_tests.rs
- GlRenderer
- ModalAction
- Shape
- WeaponSlot
- CorridorEvent
- refresh_geometry
- DynamicTargetKind
- Name
- SessionHazardKind
- InteractiveMarkerKind
- Item
- HackFaction
- VehicleKind
- Scene
- CollisionDisplay
- HackMode

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 185 edges
2. `DynamicObstacle` - 56 edges
3. `DecisionFrame` - 53 edges
4. `V` - 53 edges
5. `Local3DPath` - 51 edges
6. `ReachabilityTable` - 48 edges
7. `TasAction` - 46 edges
8. `SkillDirective` - 44 edges
9. `SkillContext` - 44 edges
10. `IndoorNavMesh` - 44 edges

## Surprising Connections (you probably didn't know these)
- `Decision` --references--> `LocomotionPolicy`  [INFERRED]
  docs/adr/0028-clean-slate-4-layer-navigation.md → apps/wf-overlay/src/types.ts
- `План внедрения` --references--> `Process`  [INFERRED]
  docs/adr/0029-cross-platform-linux-wayland-kde.md → tools/dumper/wfmem.py
- `4.2. Протяжка через протокол и конфиг (минимальный дифф)` --references--> `applyLocalTune()`  [INFERRED]
  docs/research/node-variant-vision-overlay.md → apps/wf-overlay/src/App.tsx
- `4.2. Протяжка через протокол и конфиг (минимальный дифф)` --references--> `normalizeStateResponse()`  [INFERRED]
  docs/research/node-variant-vision-overlay.md → apps/wf-overlay/src/api.ts
- `Важное уточнение про `TuneParams`` --references--> `normalizeStateResponse()`  [INFERRED]
  docs/research/node-variant-vision-overlay.md → apps/wf-overlay/src/api.ts

## Import Cycles
- 1-file cycle: `apps/warframe-tas/src/main.rs -> apps/warframe-tas/src/main.rs`
- 2-file cycle: `crates/wf_proto/src/lib.rs -> crates/wf_proto/src/workers.rs -> crates/wf_proto/src/lib.rs`
- 2-file cycle: `crates/wf_autopilot/src/abilities.rs -> crates/wf_autopilot/src/physics.rs -> crates/wf_autopilot/src/abilities.rs`
- 2-file cycle: `crates/wf_proto/src/dev_proto.rs -> crates/wf_proto/src/lib.rs -> crates/wf_proto/src/dev_proto.rs`
- 2-file cycle: `crates/wf_proto/src/contracts.rs -> crates/wf_proto/src/lib.rs -> crates/wf_proto/src/contracts.rs`
- 2-file cycle: `apps/wf-dev/src/live.rs -> apps/wf-dev/src/main.rs -> apps/wf-dev/src/live.rs`
- 2-file cycle: `apps/wf-dev/src/replay_cmd.rs -> apps/wf-dev/src/replay_geo.rs -> apps/wf-dev/src/replay_cmd.rs`
- 2-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/barriers.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/barriers.rs`
- 2-file cycle: `crates/wf_autopilot/src/director/entity_predicates.rs -> crates/wf_autopilot/src/director/mod.rs -> crates/wf_autopilot/src/director/entity_predicates.rs`
- 2-file cycle: `crates/wf_autopilot/src/guards/mod.rs -> crates/wf_autopilot/src/guards/safety.rs -> crates/wf_autopilot/src/guards/mod.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`
- 2-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/lib.rs`
- 2-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/lib.rs -> crates/wf_replay/src/replay.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/scene.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/geometry_audit.rs`
- 3-file cycle: `crates/wf_replay/src/geometry_audit.rs -> crates/wf_replay/src/lib.rs -> crates/wf_replay/src/root_cause.rs -> crates/wf_replay/src/geometry_audit.rs`

## Communities (175 total, 20 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.09
Nodes (48): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+40 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.07
Nodes (55): norm_xz_or(), sweep_corridor_forward(), detect_approach_curb(), horizontal_wall_blocked(), ray_blocked(), compensate_dj_momentum(), detect_curb_step(), predicts_air_wall_hit() (+47 more)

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
Cohesion: 0.08
Nodes (40): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+32 more)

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
Cohesion: 0.26
Nodes (16): build_frame(), build_frame_with(), Capture, capture(), capture_with(), header(), live_snapshot(), Process (+8 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.11
Nodes (31): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), CEILING_RAY_FLOOR_EPS_M, CEILING_RAY_TOP_M (+23 more)

### Community 11 - "KeySequencer"
Cohesion: 0.15
Nodes (6): KeyPhase, KeySequencer, .MAX_FRAME_DT_MS, .MAX_PHASE_MS, .MIN_FRAME_DT_MS, .MIN_PHASE_MS

### Community 12 - "ReachCombo"
Cohesion: 0.22
Nodes (12): fill_interior_gaps(), ReachCombo, BjAirRoll, BjDoubleJump, BjDoubleJumpAirRoll, BulletJump, Flight3D, None (+4 more)

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.14
Nodes (30): ACTIVE_FLAG, classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored() (+22 more)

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
Cohesion: 0.09
Nodes (37): bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData, TilePolyMesh (+29 more)

### Community 20 - "engine.rs"
Cohesion: 0.04
Nodes (58): ARBITER_TEL, build_nav_v2_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), CLOSE_BLOCK_CLEARANCE_M, collect_combat_candidates(), collect_dynamic_targets(), CONFIG (+50 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "wf_autopilot/src/lib.rs"
Cohesion: 0.06
Nodes (48): PlannerDirective, compute_ground_wasd(), SCAN_CTRL, SCAN_SHIFT, SCAN_SPACE, CombatAction, Melee, None (+40 more)

### Community 23 - "NavV2Pipeline"
Cohesion: 0.09
Nodes (11): nav_v2_bj_reject(), GOAL_CHANGED_DIST_M, SCAN_ARCHWING_LAUNCHER, SCAN_KDRIVE_LAUNCHER, CompositeNavV2Extension<'a, 'b>, GRAVITY_M_S2, LANDSCAPE_OFF_CORRIDOR_XZ_M, min_dist_xz_to_polyline() (+3 more)

### Community 25 - "make_base_input"
Cohesion: 0.15
Nodes (15): sample_camera_kinematics(), sample_camera_kinematics_has_zero_spike_after_reset(), PredictiveArbiterInput<'static>, NavV2TickInput, AgentState, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics() (+7 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.09
Nodes (22): active(), cli_arg_value(), CloseHandle(), CreateMutexW(), D3DKMTSetProcessSchedulingPriorityClass(), ERROR_ALREADY_EXISTS, GetAsyncKeyState(), GetCurrentProcess() (+14 more)

### Community 27 - "HazardDetector"
Cohesion: 0.18
Nodes (5): DoorApproachTrack, HazardDetector, HazardTickInput, polyline_intersects_hazard(), SessionHazard

### Community 28 - "InputRequest"
Cohesion: 0.40
Nodes (5): InputRequest, Click, Key, Move, Type

### Community 29 - "Snapshot"
Cohesion: 0.11
Nodes (16): LIVE_HUD_WAYPOINT, classify_hitproxy_weakpoint_multiplier(), hitproxy_classifier_filters_generic_and_ranks_weakspots(), is_selected(), label(), LIVE, LIVE_PLAYER, Object (+8 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (37): ControlPanel(), isWeb(), renderActiveTab(), renderPrimaryActions(), showLabels(), FLAT_TABS, NAV_GROUPS, NavGroupDef (+29 more)

### Community 31 - "adapters.rs"
Cohesion: 0.05
Nodes (36): FLIGHT_BOOST_MIN_CHORD_M, FLIGHT_LOS_SCAN_M, FLIGHT_STANDARD_CAPSULE_R_M, FLIGHT_TITANIA_CAPSULE_R_M, FLIGHT_WALL_REPULSION_CLR_M, GAUSS_RUSH_MIN_STRAIGHT_M, LANDSCAPE_DOORWAY_WIDTH_M, LANDSCAPE_GOAL_REACHED_M (+28 more)

### Community 32 - "abilities.rs"
Cohesion: 0.07
Nodes (22): AbilityBuildParams, clear_los_range_m(), should_cancel_gauss_rush(), step_archwing_6dof(), step_kdrive_turn(), wrap_pi(), norm2(), norm3() (+14 more)

### Community 33 - "Warframe Tools"
Cohesion: 0.08
Nodes (28): FrameAbilityToggles, FrameSourceMode, HackMode, LocomotionPolicy, LocomotionStateDto, StateResponse, 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko` (+20 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.10
Nodes (33): guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), audit_corridor_clips(), IndoorCorridorQuery, plan_indoor_corridor(), mark_respawn_pits(), plan_indoor_navmesh(), plan_indoor_navmesh_with_pricer() (+25 more)

### Community 37 - "vitals.rs"
Cohesion: 0.12
Nodes (28): LIVE_VITALS, decode_enc_f32(), decode_enc_i32(), decode_enc_i32_and_f32_roundtrip_and_reject_bad_shadow(), decode_enc_u16(), decode_enc_u16_matches_live_paris_probe(), deref_handle(), KEY_F32 (+20 more)

### Community 38 - "devDependencies"
Cohesion: 0.07
Nodes (32): dependencies, solid-js@^1.9.5, @tauri-apps/api@^2.5.0, devDependencies, jsdom@^26.1.0, @solidjs/testing-library@^0.8.10, tailwindcss@^4.1.4, @tailwindcss/vite@^4.1.4 (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (60): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), run_elapsed(), runs_log_file(), abort_to_orbiter() (+52 more)

### Community 40 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.21
Nodes (18): guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing(), hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route(), hazard_recovery_exits_updraft_column_with_single_lateral_air_roll_and_zero_vertical_oscillation(), hazard_recovery_static_pin_exempts_stop_goal_interact_and_opening_door_under_1_2s() (+10 more)

### Community 41 - "GoalRouter"
Cohesion: 0.11
Nodes (8): CorridorRebuildEvent, GoalChanged, HazardIntersected, Initial, OffCorridor, GoalRouter, GoalRouteUpdate, RebuildEventCounts

### Community 42 - "tas_core_tests.rs"
Cohesion: 0.15
Nodes (8): SpeedCalibrator, .MAX_SCALE, .MIN_CLEARANCE_M, .MIN_SCALE, .MIN_SINCE_IMPULSE_MS, box_tris(), floor_quad(), physics_never_tunnels_through_thin_wall()

### Community 43 - "modal_worker.rs"
Cohesion: 0.08
Nodes (32): DEFAULT_POLL_HZ, EndlessVoteResolution, evaluate_modal_frame(), FALLBACK_CONTINUE_VH, FALLBACK_EXTRACT_VH, MAX_POLL_HZ, MIN_POLL_HZ, modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle() (+24 more)

### Community 44 - "compilerOptions"
Cohesion: 0.12
Nodes (15): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+7 more)

### Community 45 - "PolicyAdapter"
Cohesion: 0.12
Nodes (14): AbilityTrigger, any_frame_ability_allowed(), FlightFollowCorridor, FlightFollowDecision, FlightKind, Archwing, Sharkwing, Titania (+6 more)

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 48 - "async_writer.rs"
Cohesion: 0.10
Nodes (11): async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, DEFAULT_CTRL_CAPACITY, DEFAULT_FRAME_CAPACITY, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), minimal_scene(), seam2_wfs3_async_roundtrip_hotspot_sectors_and_route_version_continuity(), SharedCounters (+3 more)

### Community 49 - "reader.rs"
Cohesion: 0.06
Nodes (42): ACTIVE_FLAG, AVATAR_TRACKER, AvatarTracker, blocks_movement(), camera_axes(), CAMERA_VTABLE_RVA, categories(), client_rect() (+34 more)

### Community 50 - "WorkerId"
Cohesion: 0.05
Nodes (29): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker, GrineerSolverWorker, NarmerSolverWorker, WorkerId, Archwing (+21 more)

### Community 51 - "input_lease.rs"
Cohesion: 0.11
Nodes (18): global_input_lease(), InputLeaseManager, InputLeaseManager<PlatformInputBackend>, KeyIn, MockEvent, CursorPos, Key, MouseBtn (+10 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.06
Nodes (33): AB_ROUTE_Y_OFFSET, above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakerHandle, BORDER_Y_OFFSET, build_static_overlay_buffers() (+25 more)

### Community 53 - "ReachabilityTable"
Cohesion: 0.05
Nodes (59): pricer_without_wall_hop(), flight_capsule_clear(), lift_floor_waypoint_for_flight(), aerial_caps(), AIRBORNE_LINK_CAP, BorderSample, ceiling_y(), classify_and_verify() (+51 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.13
Nodes (16): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, Json, Toml, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), LOCOMOTION_KEYS (+8 more)

### Community 55 - "arrival.rs"
Cohesion: 0.05
Nodes (36): AIR_HARD_LANDING_VY_M_S, AIR_HOT_SPEED_M_S, ARRIVAL_ENGAGE_DIST_XZ_M, ARRIVAL_MAX_DY_M, ArrivalTargetKind, Console, ExtractionPad, InteractX (+28 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.07
Nodes (5): generate_connected_corpus_board(), INTERNAL_EDGES, randomized_50_grineer_wheels_solve_100_percent_with_zero_untoggles(), Rng, wrap_diff()

### Community 58 - "MoveMode"
Cohesion: 0.12
Nodes (16): DesyncCorrection, ExitFlightForInteract, None, ResetToParkourAir, DesyncObserver, .ENERGY_STALL_MS, .GRAVITY_DESYNC_MS, .GRAVITY_FALL_VY_M_S (+8 more)

### Community 59 - "executor.rs"
Cohesion: 0.08
Nodes (28): resolve_stop_dist(), AheadWindow, AIR_BRAKE_HORIZON_S, AIR_DJ_LATERAL_ERR_M, AIR_DJ_TURN_RAD, AIR_ROLL_MIN_STRAIGHT_M, AIR_ROLL_MIN_T_AIR_S, BJ_DOORWAY_EXIT_STRAIGHT_M (+20 more)

### Community 60 - "App.tsx"
Cohesion: 0.11
Nodes (38): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+30 more)

### Community 61 - "replay_cmd.rs"
Cohesion: 0.09
Nodes (28): replay_commands_work_in_pure_3d_and_reject_map_subcommands(), args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind() (+20 more)

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.06
Nodes (25): 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences, Considered Options (+17 more)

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
Nodes (52): direct_fallback_path(), GOAL_ON_CORRIDOR_XZ_M, GOAL_ON_CORRIDOR_Y_M, GoalRouteInput, OFF_CORRIDOR_XZ_M, OFF_CORRIDOR_Y_M, plan_navmesh_with_boxes(), polyline_len() (+44 more)

### Community 68 - "guard_orchestrator_tests.rs"
Cohesion: 0.05
Nodes (27): GuardContext, GuardOrchestrator, .TIER_ORDER, GuardWorker, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard (+19 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.22
Nodes (8): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), read_linked_effect_pos(), _read_u32(), _read_u64(), _read_vec3()

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (7): _longest_anchor(), parse_pattern(), parse_pe_sections(), resolve_rip_rva(), scan_pattern(), scan_rvas(), to_cs2_offsets()

### Community 73 - "ReplaySender"
Cohesion: 0.10
Nodes (11): IncidentRecord, ReplayEvent, DecisionTick, FinishRun, FlushAndClose, Incident, RouteUpdate, StartRun (+3 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.25
Nodes (16): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_high_speed_wall_slam_even_with_air_jump_remaining(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor(), curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall() (+8 more)

### Community 75 - "triangulate.rs"
Cohesion: 0.10
Nodes (58): wf_bake_tile_polymesh(), append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere() (+50 more)

### Community 76 - "dev_api.rs"
Cohesion: 0.06
Nodes (47): append_ocr_log(), apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_summary() (+39 more)

### Community 77 - "DecisionFrame"
Cohesion: 0.17
Nodes (17): add3(), append_player_geometry(), camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), compute_camera_vp(), compute_camera_vp_handles_all_three_modes(), desired_follow_geometry(), dir_from_yaw_pitch(), draw_3d_viewport() (+9 more)

### Community 78 - "wf-replay/src/main.rs"
Cohesion: 0.12
Nodes (7): apply_theme(), inspected_key(), InspectedKey, main(), ReplayApp, sync_layer_visibility(), sync_layer_visibility_syncs_dynamic_obstacles_and_3d()

### Community 79 - "SkillContext"
Cohesion: 0.15
Nodes (9): ArrivalDecision, ArrivalInput, effective_interact_radius(), PrecisionArrivalController, SkillContext, SkillDirective, SkillExtension, CompositeNavV2Extension (+1 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.06
Nodes (45): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_targets(), append_dynamic_targets_emits_geometry_for_npcs_and_combat_target(), append_inspected_highlight() (+37 more)

### Community 81 - ".evaluate"
Cohesion: 0.24
Nodes (6): chase_atom(), DirectorConfig, hold_atom(), interact_atom(), nearest(), RawAtom

### Community 82 - "Process"
Cohesion: 0.27
Nodes (4): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process

### Community 83 - "PxPerRadCalibrator"
Cohesion: 0.25
Nodes (6): PxPerRadCalibrator, .MAX_OBS_RAD, .MAX_PX_PER_RAD, .MIN_OBS_RAD, .MIN_PX_PER_RAD, .MIN_SENT_PX

### Community 85 - "InputLeaseOwner"
Cohesion: 0.11
Nodes (12): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<B>, MockBackend, priority_preemption_releases_all_keys_on_owner_switch(), InputLeaseOwner, CinematicSkip, DevApiOrLauncher, FocusGuard (+4 more)

### Community 86 - "eelog.rs"
Cohesion: 0.07
Nodes (38): arm(), ARMED_WINDOW, cinematic_skip_routes_through_input_lease_and_respects_priority(), CINEMATIC_SKIP_TTL, dispatch_cinematic_skip_key(), eelog_reopen_detects_file_replacement_even_when_new_file_is_larger(), EeLogEvent, BountyStageChanged (+30 more)

### Community 87 - "navmesh_worker.rs"
Cohesion: 0.18
Nodes (13): ArcSlot, BatchSnapshot, Focus, IMMEDIATE_PRIORITY_RADIUS_M, MockSnapshot, NavMeshWorker, pick_next_tile(), player_dist_xz() (+5 more)

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.13
Nodes (4): ElevatorRide, WorldBarrierWorker, MissionDirector, RespawnPit

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.10
Nodes (15): WfNavMesh, WfNavMeshQuery, wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path() (+7 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.12
Nodes (14): blocking_orokin_pressure_plate_routes_walk_over_and_cools_down_while_ignoring_side_traps(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), endless_vote_modal_clicks_battle_until_target_rotations_then_extract(), ent(), mid_mission_lotus_capture_to_exterminate_and_lockdown_reset_stop_gates_preserving_session_pits(), mobile_defense_and_carryables_pick_up_datamass_before_console_and_defend(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue() (+6 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.09
Nodes (31): rgba_frame_to_rgb_image_preserves_channels(), RgbaFrame, paint_disc_vh(), paint_segment_vh(), render_synthetic_endless_vote_frame(), CorpusHexExtraction, detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance() (+23 more)

### Community 93 - "PhysicsModel"
Cohesion: 0.25
Nodes (6): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel

### Community 94 - "session_hazards.rs"
Cohesion: 0.09
Nodes (22): DOOR_APPROACH_RANGE_M, DOOR_MATCH_RADIUS_M, DOOR_OPEN_MOVE_M, DOOR_STUCK_TIMEOUT_S, DOOR_TRACK_STALE_S, LOCKED_DOOR_TTL_S, MAX_SESSION_HAZARDS, PIT_DEDUP_XZ_M (+14 more)

### Community 95 - "physx.rs"
Cohesion: 0.09
Nodes (22): capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), CELL, classify_dynamic_box(), DYN_MIN_EXTENT, DYN_MOVEMENT_BITS, dynamic_obstacle_filter_keeps_void_barriers_and_doors_while_excluding_npcs_and_view_meshes(), FLAG_TRIGGER, is_dynamic_obstacle() (+14 more)

### Community 96 - "GeometrySnap"
Cohesion: 0.14
Nodes (11): GeometrySnap, GeomSnap, Box, Capsule, Convex, Height, Mesh, Sphere (+3 more)

### Community 97 - "arbiter.rs"
Cohesion: 0.05
Nodes (57): CursorModeStepOutput, DEFAULT_MAX_ACCEL_RAD_S2, DEFAULT_PRE_ALIGN_CONE_RAD, HARD_MAX_ACCEL_RAD_S2, SCurveStepOutput, CALIB_SETTLE_MS, FlatInputOwner, CombatAim (+49 more)

### Community 98 - "wfs3_navmesh_bench.rs"
Cohesion: 0.23
Nodes (13): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+5 more)

### Community 99 - "minigames.rs"
Cohesion: 0.07
Nodes (46): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), CIPHER_FALLBACK_TIMEOUT_S, CONSOLE_SOLVER_TIMEOUT_S, CORPUS_HEX_PITCH_H, CORPUS_INTERNAL_EDGES, corpus_oob_mask(), CorpusClick, CorpusSolution (+38 more)

### Community 100 - "CarryItemKind"
Cohesion: 0.29
Nodes (6): CarryItemKind, Amphora, CoolantCanister, DataMass, PowerCell, VoidKey

### Community 101 - "TasAction"
Cohesion: 0.09
Nodes (19): is_impulse_aligned(), TasAction, AbilityCast, AimGlide, AirRoll, BrakeDoubleJump, BulletJump, DoubleJump (+11 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.12
Nodes (14): _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr(), _probe_active_provider() (+6 more)

### Community 103 - "director/mod.rs"
Cohesion: 0.10
Nodes (20): BOUNTY_CONFIRM_NORM, bounty_tier_slot_norm(), CAPTURE_TO_EXTERMINATE_FALLBACK_S, DirectorDecision, HACK_CENTER_NORM, HACK_CIPHER_BTN_NORM, LIFE_SUPPORT_CRITICAL_PCT, TypedMissionFlags (+12 more)

### Community 105 - "capture.rs"
Cohesion: 0.06
Nodes (38): bgra_to_rgba(), BI_RGB, BitBlt(), bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls() (+30 more)

### Community 106 - ".new"
Cohesion: 0.33
Nodes (8): drop_shuts_down_cleanly_while_idle_and_while_baking(), empty_geom(), indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks(), NavMeshWorker<D>, parallel_batch_driver_publishes_immediate_player_priority_first_then_full_mission_and_links(), prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot(), wait_until(), world_pointer_change_resets_driver_and_rebuilds_without_stale_leak()

### Community 107 - "Kind"
Cohesion: 0.10
Nodes (19): kind_name(), Geom, Box, Capsule, Convex, Height, Mesh, Sphere (+11 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.13
Nodes (8): classes_from_snapshot(), code(), export(), rust_offsets_code(), _build_synthetic_pe(), _pack_rip_disp32(), SigScannerTests, place()

### Community 109 - "types.rs"
Cohesion: 0.15
Nodes (10): AREA_HAZARD, AREA_LOW_CEIL, AREA_PARKOUR, AREA_PIT, AREA_WALKABLE, DynamicCostBox, LinkCostFn, NavMeshQueryBackend (+2 more)

### Community 112 - "build_level_buffers"
Cohesion: 0.16
Nodes (17): append_dynamic_obstacles(), append_ribbon_segment(), append_world_dynamic_obstacles(), build_level_buffers(), ceiling_cut_filters_geometry_above_player_plus_height(), cross3(), dot3(), dynamic_obstacle_color() (+9 more)

### Community 113 - "execute_run"
Cohesion: 0.14
Nodes (8): build_trace_report(), execute_reload(), execute_run(), clear_trace(), current_or_last_replay_id(), request_shutdown(), set_enabled(), set_run_mission()

### Community 115 - "entity_dump.py"
Cohesion: 0.23
Nodes (14): _active_rvas(), capture(), find_warframe_pid(), header(), main(), names(), ProcessEntry32W, qword() (+6 more)

### Community 116 - "wf_spatial/src/physics.rs"
Cohesion: 0.11
Nodes (19): AIR, DT, FLAT, Floor, K_1, K_5, K_A, K_CTRL (+11 more)

### Community 117 - "MovementProfile"
Cohesion: 0.12
Nodes (13): configured_port(), ALL_PROFILES, parse_profile(), profile_label(), MovementProfile, Flight3D, GaussRush, NovaPortal (+5 more)

### Community 118 - "serialize"
Cohesion: 0.08
Nodes (25): HotspotGeometryContext, normalize_action_name(), sector_id_for_pos(), aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind (+17 more)

### Community 121 - "Local3DPath"
Cohesion: 0.17
Nodes (23): angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), DOORWAY_LINTEL_DEFAULT_H_M, DOORWAY_WIDTH_M, first_nonzero_dir_xz(), geom_turn_angle(), initial_corridor_dir_xz() (+15 more)

### Community 122 - ".read_dynamic_near"
Cohesion: 0.32
Nodes (9): actor_array(), actors(), Memory, MeshCache, np_physics(), Rd, Rd<'_, M>, read_actor() (+1 more)

### Community 124 - "InputBackend"
Cohesion: 0.11
Nodes (3): RecordingBackend, InputBackend, StubInputBackend

### Community 125 - "nav_v2_world_tests.rs"
Cohesion: 0.15
Nodes (7): build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected(), respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only(), tick_input(), updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh()

### Community 127 - "WfTilePolyMesh"
Cohesion: 0.09
Nodes (17): WfTilePolyMesh, RcGuard, chf, cset, dmesh, pmesh, solid, wf_free_tile_polymesh() (+9 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.12
Nodes (4): DY_MAX, best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 130 - "String"
Cohesion: 0.11
Nodes (19): append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_obs_fingerprint(), dyn_targets_fingerprint(), dynamic_obstacles_fingerprint(), dynamic_targets_delta_roundtrip_and_clear() (+11 more)

### Community 131 - "V"
Cohesion: 0.16
Nodes (20): add(), cell(), conj(), cross(), dot(), inv_dir(), Mesh, mesh_bvh_finds_the_same_hits_as_brute_force() (+12 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.12
Nodes (12): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+4 more)

### Community 133 - "DirectorObservation"
Cohesion: 0.31
Nodes (9): BarrierAction, BarrierEvaluation, is_blocking_pressure_plate(), is_destructible_grate(), is_elevator_panel(), is_force_hazard(), is_nearby_console_control(), DirectorObservation (+1 more)

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.06
Nodes (30): WfNavMesh, WfNavMeshQuery, WfTilePolyMesh, WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m (+22 more)

### Community 136 - "SceneDump"
Cohesion: 0.22
Nodes (6): binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), SCENE_MAGIC, SceneDump, SceneMeta, SceneMetaOwned, wfs3_loader_rejects_legacy_wfs2_json_and_garbage()

### Community 137 - "sense_capabilities_with_suit"
Cohesion: 0.30
Nodes (14): classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), dist3(), hierarchy_matches_any(), is_archwing_entity(), is_capability_or_marker_class() (+6 more)

### Community 138 - "game_window"
Cohesion: 0.19
Nodes (11): all_types(), CloseHandle(), CreateToolhelp32Snapshot(), EnumWindows(), game_window(), live_dynamic_masks(), live_enemies(), live_geometry() (+3 more)

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "TelemetrySanitizer"
Cohesion: 0.25
Nodes (4): TelemetrySanitizer, .MAX_CAM_DT_S, .MAX_LIVE_CLEARANCE_M, .MIN_CAM_DT_S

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
Nodes (12): HudDoorwayWaypoint, latest_hud_waypoint(), latest_hud_waypoint_telemetry(), publish_live_hud_waypoint(), publishes_and_clears_live_hud_waypoint(), HudWaypointKind, Doorway, Extraction (+4 more)

### Community 145 - "tick"
Cohesion: 0.28
Nodes (10): project(), rarity(), f32_at(), finite(), PHYSX_TARGET, publish(), sleep_unless(), start() (+2 more)

### Community 146 - "RuntimeRvas"
Cohesion: 0.28
Nodes (11): find_pe_section(), refine_vtables_from_memory(), refines_vtables_via_self_handle_cross_ref_when_unmatched(), resolve_rip_rva(), resolve_rvas_from_pe_bytes(), resolve_rvas_from_text(), resolve_rvas_with_mask(), resolves_shifted_rip_relative_signatures_in_text_section() (+3 more)

### Community 148 - "IndoorNavMesh"
Cohesion: 0.07
Nodes (18): MockDriver, TileBakeDriver, BakedPayload, FUNNEL_MAX_INWARD_PULL_M, FUNNEL_PORTAL_PULL_RATIO, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner (+10 more)

### Community 149 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 150 - "landscape/mod.rs"
Cohesion: 0.06
Nodes (31): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CELL_DEEP_WATER, CELL_HAS_GROUND, CELL_HOLE, CELL_TALL_OBSTACLE, detect_world_topology() (+23 more)

### Community 151 - "FakeMem"
Cohesion: 0.42
Nodes (3): build_full_fixture(), delegation_flags_and_wrong_vtable_skip_fields_safely(), FakeMem

### Community 152 - "draw_dynamic_target_labels"
Cohesion: 0.24
Nodes (7): CameraMode, FirstPerson, Follow, FreeFly, draw_3d_hud_overlay(), draw_dynamic_target_labels(), project_to_screen()

### Community 153 - "CapabilitySnapshot"
Cohesion: 0.24
Nodes (9): PolicyAdapterInput<'a>, classifies_all_six_warframes_and_generic_fallback(), default_capability_snapshot(), detects_carryable_attachment_and_nullifier_bubble_proximity(), obj(), sense_capabilities_from_objects(), sense_capabilities_from_snapshot(), senses_archwing_kdrive_and_operator_vehicles() (+1 more)

### Community 154 - "Snapshot"
Cohesion: 0.40
Nodes (3): BatchMockDriver, worker_loop(), Snapshot

### Community 155 - "SkillState"
Cohesion: 0.20
Nodes (9): SkillState, AirChain, CornerSlideRoll, FlightFollow, GuidedClimb, GuidedDrop, HazardRecovery, ParkourLaunch (+1 more)

### Community 156 - "ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)"
Cohesion: 0.20
Nodes (9): ADR-0029: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton), Consequences, Considered Options, Context, Decision, Критерии проверки каждой фазы, План внедрения, Правила для кода (действуют с Фазы 1) (+1 more)

### Community 157 - "eval_single"
Cohesion: 0.17
Nodes (13): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), extraction_pad_sweeps_after_3s_motionless_hold(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals(), ignores_targets_on_different_floor_or_outside_engage_range() (+5 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.11
Nodes (20): SCAN_1, SCAN_2, SCAN_3, SCAN_4, SCAN_5, all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight() (+12 more)

### Community 160 - "ModalAction"
Cohesion: 0.22
Nodes (9): ModalAction, CipherBlocked, ConfirmBounty, ManualHackSolve, None, PressCipherHotkey, SelectBountyTier, VoteBattle (+1 more)

### Community 161 - "Shape"
Cohesion: 0.25
Nodes (5): xform_shape_point(), geometry_from_shapes_handles_extreme_and_non_finite_bounds(), qmul(), scale_apply(), Shape

### Community 162 - "WeaponSlot"
Cohesion: 0.29
Nodes (7): LIVE_WEAPON, WeaponSlot, Melee, Primary, Secondary, Unknown, WeaponState

### Community 163 - "CorridorEvent"
Cohesion: 0.29
Nodes (7): CorridorEvent, Clear, Corner, Doorway, LowVent, ParkourEdge, StopGoal

### Community 164 - "refresh_geometry"
Cohesion: 0.38
Nodes (3): capture_visual_static(), read_visual_static(), refresh_geometry()

### Community 165 - "DynamicTargetKind"
Cohesion: 0.29
Nodes (7): DynamicTarget, DynamicTargetKind, CaptureTarget, Destructible, Enemy, Npc, Objective

### Community 166 - "Name"
Cohesion: 0.47
Nodes (6): Name, describe(), Entry, Frame, Registry, snapshot_names()

### Community 167 - "SessionHazardKind"
Cohesion: 0.40
Nodes (4): SessionHazardKind, LockedDoor, RespawnPit, UpdraftCylinder

### Community 168 - "InteractiveMarkerKind"
Cohesion: 0.40
Nodes (5): InteractiveMarkerKind, BountyNpcConversation, CarryablePickup, CipherConsole, ElevatorCallOrSwitch

### Community 169 - "Item"
Cohesion: 0.40
Nodes (5): Item, Err, Obj, Skip, Obj

### Community 170 - "HackFaction"
Cohesion: 0.40
Nodes (5): HackFaction, Corpus, Grineer, Narmer, Unknown

### Community 171 - "VehicleKind"
Cohesion: 0.40
Nodes (5): VehicleKind, Archwing, KDrive, None, Operator

### Community 172 - "Scene"
Cohesion: 0.50
Nodes (4): Scene, Approach, Extraction, Landing

### Community 173 - "CollisionDisplay"
Cohesion: 0.50
Nodes (4): CollisionDisplay, Off, Shaded, Wireframe

### Community 174 - "HackMode"
Cohesion: 0.50
Nodes (4): HackMode, AutoCipherWithFallback, CipherOnly, ManualSolverOnly

## Knowledge Gaps
- **393 isolated node(s):** `Failed`, `MissionControlReady`, `WaveOrRoundCompleted`, `EndlessRotationPrompt`, `BountyStageChanged` (+388 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1440 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `V`, `TelemetrySanitizer`, `IndoorNavMesh`, `landscape/mod.rs`, `NavV2Pipeline`, `wf_autopilot/src/lib.rs`, `make_base_input`, `Snapshot`, `eval_single`, `adapters.rs`, `abilities.rs`, `Shape`, `indoor_navmesh_router_tests.rs`, `PolicyAdapter`, `navmesh_overlay.rs`, `ReachabilityTable`, `arrival.rs`, `executor.rs`, `nav_v2_executor_tests.rs`, `triangulate.rs`, `DecisionFrame`, `replay_3d.rs`, `navmesh_worker.rs`, `physx.rs`, `GeometrySnap`, `wfs3_navmesh_bench.rs`, `.new`, `Kind`, `Local3DPath`, `.read_dynamic_near`?**
  _High betweenness centrality (0.103) - this node is a cross-community bridge._
- **What connects `Failed`, `MissionControlReady`, `WaveOrRoundCompleted` to the rest of the system?**
  _393 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09465891062929667 - nodes in this community are weakly interconnected._
- **Why does `d3()` connect `Geometry` to `vertical_recovery.rs`, `DirectorObservation`, `engine.rs`, `IndoorNavMesh`, `wf_autopilot/src/lib.rs`, `NavV2Pipeline`, `landscape/mod.rs`, `make_base_input`, `adapters.rs`, `abilities.rs`, `ReachabilityTable`, `executor.rs`, `SensedEntity`, `dev_api.rs`, `session_hazards.rs`, `wfs3_navmesh_bench.rs`, `director/mod.rs`, `types.rs`, `Local3DPath`, `nav_v2_world_tests.rs`?**
  _High betweenness centrality (0.034) - this node is a cross-community bridge._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07243195785776997 - nodes in this community are weakly interconnected._
- **Why does `SkillDirective` connect `SkillContext` to `arbiter.rs`, `vertical_recovery.rs`, `TasAction`, `nav_v2_executor_tests.rs`, `SkillState`, `PolicyAdapter`, `engine.rs`, `NavV2Pipeline`, `wf_autopilot/src/lib.rs`, `arrival.rs`, `Local3DPath`, `executor.rs`, `eval_single`, `adapters.rs`?**
  _High betweenness centrality (0.029) - this node is a cross-community bridge._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
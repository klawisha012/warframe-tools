# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 156 files · ~306,248 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3680 nodes · 10015 edges · 152 communities (145 shown, 7 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 339 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `0ee248a7`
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
- reader.rs
- geometry_audit.rs
- KeySequencer
- ReachabilityTable
- hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- launcher_worker.rs
- capability_reader.rs
- ocr_worker.rs
- ffi.rs
- engine.rs
- OverlaySnapshot
- tas_combat.rs
- NavV2Pipeline
- SCurveCameraArbiter
- make_base_input
- warframe-tas/src/main.rs
- HazardDetector
- global_input_lease
- Snapshot
- TabViews.tsx
- tas_arbiter_combat_tests.rs
- TasPhysics
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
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
- adapters.rs
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- IndoorNavMeshDriver
- AsyncReplayWriter
- abilities.rs
- AgentState
- input_lease.rs
- navmesh_overlay.rs
- generate_parkour_links
- UnifiedTasConfig
- RgbaFrame
- AbilityBuildParams
- FakeMem
- DesyncObserver
- executor.rs
- api.ts
- replay_cmd.rs
- tauri.conf.json
- ARCHITECTURE.md
- Warframe Tools
- SensedEntity
- permissions
- funnel.rs
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- nav_v2_executor_tests.rs
- triangulate.rs
- dev_api.rs
- App.tsx
- plan_indoor_navmesh_with_dynamics
- DynamicObstacle
- replay_3d.rs
- MissionDirector
- Process
- PxPerRadCalibrator
- InputLeaseOwner
- eelog.rs
- TileCoord
- WorldBarrierWorker
- wf_recast_shim.cpp
- audit_route_3d
- director_tests.rs
- ui_vision.rs
- PhysicsModel
- LoadoutPolicyDto
- tas_abilities_tests.rs
- Iso
- PredictiveInputArbiter
- wfs3_navmesh_bench.rs
- minigames.rs
- .eval_p2_carry_to_socket
- ocr_worker.py
- TypedMissionFlags
- capture.rs
- .new
- ReplayStore
- test_sig_scanner.py
- types.rs
- Rust overlay
- ExportTests
- cs2_export.py
- Option
- Навигация и маршрут на миникарте
- entity_dump.py
- start_planner_thread
- MovementProfile
- root_cause.rs
- ProcessDiscoveryTests
- triage-labels.md
- Local3DPath
- offmesh_links.rs
- ReplaySession
- evaluate_live_mission
- nav_v2_world_tests.rs
- RcGuard
- reachability_tests.rs
- recast_ffi_tests.rs
- String
- Geometry
- WfQueryFilter
- DirectorObservation
- Issue tracker: GitHub
- wf_recast_shim.h
- FakeBackend
- WfBakeConfig
- .with_backend
- WfOffMeshLink
- TelemetrySanitizer
- save_locomotion_to_toml
- WfSolidBox
- Domain Docs
- WfTilePolyMesh
- IndoorNavMesh
- WfCorridorPortal
- landscape/mod.rs
- WfSolidConvex
- eval_single
- nav_v2_adapters_tests.rs

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 177 edges
2. `DynamicObstacle` - 55 edges
3. `DecisionFrame` - 51 edges
4. `Local3DPath` - 50 edges
5. `ReachabilityTable` - 44 edges
6. `IndoorNavMesh` - 41 edges
7. `TileCoord` - 38 edges
8. `SensedEntity` - 37 edges
9. `NavV2Pipeline` - 35 edges
10. `VerticalAndRecoveryController` - 35 edges

## Surprising Connections (you probably didn't know these)
- `indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks()` --calls--> `plan_indoor_corridor()`  [INFERRED]
  apps/warframe-tas/src/runtime/navmesh_worker.rs → crates/wf_spatial/src/navmesh/corridor.rs
- `start_arbiter_thread()` --calls--> `angular_error_to_dir()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_arbiter_thread()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_arbiter_thread()` --calls--> `compute_ground_wasd()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_planner_thread()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs

## Import Cycles
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`

## Communities (152 total, 7 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.09
Nodes (43): norm_xz_or(), SkillContext, ActiveClimb, ActiveDrop, ActiveStaticRecovery, compute_wall_separation_dir_xz(), detect_drop_railing(), detect_popup_barrier_vault() (+35 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.09
Nodes (46): run_elapsed(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse, DynamicObstacleDto (+38 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.16
Nodes (14): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+6 more)

### Community 5 - "replay.rs"
Cohesion: 0.12
Nodes (43): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+35 more)

### Community 6 - "types.ts"
Cohesion: 0.08
Nodes (25): LocomotionTab(), FrameAbilityToggles, FrameKind, FrameSourceMode, FrameToggleField, frameToToggleField(), frameToTuneKey(), FrameTuneKey (+17 more)

### Community 7 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 8 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.15
Nodes (35): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+27 more)

### Community 11 - "KeySequencer"
Cohesion: 0.20
Nodes (3): KeySequencer, Option, Vec

### Community 12 - "ReachabilityTable"
Cohesion: 0.19
Nodes (11): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+3 more)

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.16
Nodes (34): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+26 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 16 - "launcher_worker.rs"
Cohesion: 0.17
Nodes (13): classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result (+5 more)

### Community 17 - "capability_reader.rs"
Cohesion: 0.07
Nodes (53): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+45 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.13
Nodes (25): OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, Drop, Into, Mutex, Option (+17 more)

### Community 19 - "ffi.rs"
Cohesion: 0.08
Nodes (32): c_void, bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData (+24 more)

### Community 20 - "engine.rs"
Cohesion: 0.10
Nodes (17): build_nav_v2_replay_records(), load_config_toml(), locomotion_toml_save_and_load_roundtrip_preserves_other_keys(), nav_v2_bj_reject(), planner_panic_guard_finalizes_replay_and_flags_panic(), release_all(), release_all_hardware_immediate(), request_shutdown() (+9 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.23
Nodes (16): ControlPanelProps, NavTabDef, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps, NumericTuneField, ObjectsTabProps (+8 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.17
Nodes (23): PlannerDirective, CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point() (+15 more)

### Community 23 - "NavV2Pipeline"
Cohesion: 0.13
Nodes (13): SkillDirective, CompositeNavV2Extension, CompositeNavV2Extension<'a, 'b>, min_dist_xz_to_polyline(), NavV2Pipeline, NavV2TickInput, NavV2TickOutput, Default (+5 more)

### Community 24 - "SCurveCameraArbiter"
Cohesion: 0.13
Nodes (7): CursorModeStepOutput, Default, Option, Self, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 25 - "make_base_input"
Cohesion: 0.22
Nodes (14): PredictiveArbiterInput<'static>, Default, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter(), end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link(), end_to_end_landscape_bridge_routes_open_world_and_triggers_archwing() (+6 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.20
Nodes (11): cli_arg_value(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result (+3 more)

### Community 27 - "HazardDetector"
Cohesion: 0.14
Nodes (12): DoorApproachTrack, HazardDetector, HazardTickInput, polyline_intersects_hazard(), B, Option, Self, Vec (+4 more)

### Community 28 - "global_input_lease"
Cohesion: 0.15
Nodes (24): global_input_lease(), Mutex, append_ocr_log(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_reload(), execute_ui_ocr() (+16 more)

### Community 29 - "Snapshot"
Cohesion: 0.16
Nodes (19): obj(), classify_hitproxy_weakpoint_multiplier(), is_selected(), label(), Name, Object, project(), Rarity (+11 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (32): FLAT_TABS, NAV_GROUPS, NavGroupDef, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon(), IconProps (+24 more)

### Community 31 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.31
Nodes (5): box_tris(), combat_does_not_shoot_through_balcony_fence_in_coll_geom(), combat_priority_and_non_weapon_mode_suppression(), Vec, weakpoint_only_aims_at_max_multiplier_and_never_falls_back_to_body()

### Community 32 - "TasPhysics"
Cohesion: 0.25
Nodes (9): clear_los_range_m(), step_archwing_6dof(), norm3(), Default, Option, Vec, StepResult, TasPhysics (+1 more)

### Community 33 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.15
Nodes (29): audit_corridor_clips(), IndoorCorridorQuery, plan_indoor_corridor(), Option, plan_indoor_navmesh(), clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata(), corner_start_separation_rejects_wall_clipping_sep(), cross_tile_wall_hop_shaft_attaches_to_start_tile_across_20m_tile_seam() (+21 more)

### Community 35 - "ArcSlot"
Cohesion: 0.23
Nodes (10): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+2 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (79): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+71 more)

### Community 40 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.13
Nodes (22): seg_walk(), guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing() (+14 more)

### Community 41 - "GoalRouter"
Cohesion: 0.14
Nodes (15): CorridorRebuildEvent, GoalRouteInput, GoalRouter, GoalRouteUpdate, plan_navmesh_with_boxes(), polyline_len(), project_polyline(), RebuildEventCounts (+7 more)

### Community 42 - "tas_core_tests.rs"
Cohesion: 0.36
Nodes (4): box_tris(), floor_quad(), physics_never_tunnels_through_thin_wall(), Vec

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (28): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+20 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "adapters.rs"
Cohesion: 0.09
Nodes (26): AbilityTrigger, any_frame_ability_allowed(), flight_capsule_clear(), FlightFollowCorridor, FlightFollowDecision, FlightKind, landscape_route_to_corridor(), LandscapeBridgeUpdate (+18 more)

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 47 - "IndoorNavMeshDriver"
Cohesion: 0.20
Nodes (6): IndoorNavMeshDriver, Arc, Default, Option, Self, Vec

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (46): AtomicU32, TraceSample, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+38 more)

### Community 49 - "abilities.rs"
Cohesion: 0.12
Nodes (4): should_cancel_gauss_rush(), step_kdrive_turn(), wrap_pi(), norm2()

### Community 50 - "AgentState"
Cohesion: 0.25
Nodes (4): AgentState, Default, Self, SpeedCalibrator

### Community 51 - "input_lease.rs"
Cohesion: 0.07
Nodes (19): dispatch_cinematic_skip_key(), RecordingBackend, B, F, Mutex, Vec, InputBackend, InputLeaseManager (+11 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (25): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings (+17 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.20
Nodes (15): BorderSample, generate_parkour_links(), quant_cm(), Vec, sample_borders(), stable_link_id(), balcony_with_railing_generates_climb_and_rejects_low_ceiling(), chasm_generates_gap_leap_and_flat_floor_does_not() (+7 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.14
Nodes (20): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), Default, LocomotionPolicy, Map (+12 more)

### Community 55 - "RgbaFrame"
Cohesion: 0.42
Nodes (4): capture_client_roi(), NormRect, RgbaFrame, Option

### Community 56 - "AbilityBuildParams"
Cohesion: 0.31
Nodes (4): AbilityBuildParams, Default, Self, Self

### Community 58 - "DesyncObserver"
Cohesion: 0.47
Nodes (3): DesyncCorrection, DesyncObserver, Option

### Community 59 - "executor.rs"
Cohesion: 0.13
Nodes (21): AheadWindow, angle_between_xz(), sweep_corridor_forward(), compute_look_and_preturn(), detect_curb_step(), dir3_from_xz_pitch(), dot2(), floor_distance_below() (+13 more)

### Community 60 - "api.ts"
Cohesion: 0.26
Nodes (22): buildDaemonBaseUrl(), fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeStateResponse(), normalizeTuneResponse() (+14 more)

### Community 61 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (22): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+14 more)

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.05
Nodes (29): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences (+21 more)

### Community 64 - "Warframe Tools"
Cohesion: 0.25
Nodes (7): 1. Модель мира и геометрия, 2. Навигация и поиск пути (`Nav v2`, слои 1–2), 3. Архитектура воркеров, безопасности и оркестрации, 4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4), 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, Warframe Tools

### Community 65 - "SensedEntity"
Cohesion: 0.17
Nodes (21): is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_objective(), is_elevator_panel() (+13 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "funnel.rs"
Cohesion: 0.22
Nodes (26): build_segment_metadata(), build_segment_metadata_cached(), crouch_corridor_sweep(), detour_blocking_dynamics(), funnel_portal_corridor(), funnel_walking_run(), FunnelVertex, insert_3d_vertical_inflections() (+18 more)

### Community 68 - "guard_orchestrator_tests.rs"
Cohesion: 0.05
Nodes (22): GuardContext, GuardOrchestrator, GuardWorker, Box, Default, Self, Send, Sync (+14 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.20
Nodes (16): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_high_speed_wall_slam_even_with_air_jump_remaining(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor(), curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall() (+8 more)

### Community 75 - "triangulate.rs"
Cohesion: 0.29
Nodes (31): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+23 more)

### Community 76 - "dev_api.rs"
Cohesion: 0.11
Nodes (39): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+31 more)

### Community 77 - "App.tsx"
Cohesion: 0.18
Nodes (14): DEFAULT_DAEMON_PORT, POLL_INTERVAL_MS, AppProps, readStoredPort(), ControlPanel(), formatLocomotionLabel(), HudBadge(), HudBadgeProps (+6 more)

### Community 78 - "plan_indoor_navmesh_with_dynamics"
Cohesion: 0.33
Nodes (11): d3(), build_dynamic_cost_boxes(), center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh_with_dynamics(), plan_indoor_navmesh_with_pricer(), B, Option (+3 more)

### Community 79 - "DynamicObstacle"
Cohesion: 0.16
Nodes (16): ArrivalDecision, ArrivalInput, ArrivalTargetKind, detect_approach_curb(), effective_interact_radius(), finite3(), horizontal_wall_blocked(), norm3_or() (+8 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.05
Nodes (106): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+98 more)

### Community 81 - "MissionDirector"
Cohesion: 0.18
Nodes (16): bounty_tier_slot_norm(), chase_atom(), DirectorConfig, DirectorDecision, hold_atom(), interact_atom(), MissionDirector, ModalAction (+8 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "PxPerRadCalibrator"
Cohesion: 0.33
Nodes (3): PxPerRadCalibrator, Default, Self

### Community 85 - "InputLeaseOwner"
Cohesion: 0.23
Nodes (4): InputLeaseManager<B>, Duration, Instant, InputLeaseOwner

### Community 86 - "eelog.rs"
Cohesion: 0.11
Nodes (33): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), eelog_reopen_detects_file_replacement_even_when_new_file_is_larger(), EeLogEvent, EeLogParser, EeLogSession, EeLogState, finish_since() (+25 more)

### Community 87 - "TileCoord"
Cohesion: 0.16
Nodes (25): BatchMockDriver, BatchSnapshot, Focus, MockDriver, MockSnapshot, NavMeshWorker, pick_next_tile(), player_dist_xz() (+17 more)

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.16
Nodes (8): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker, RespawnPit

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.17
Nodes (18): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+10 more)

### Community 90 - "audit_route_3d"
Cohesion: 0.40
Nodes (5): audit_route_3d(), OcrLogEntry, pt_aabb_dist(), Option, RouteAuditDto

### Community 91 - "director_tests.rs"
Cohesion: 0.17
Nodes (5): capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.13
Nodes (34): box_at(), analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance(), EndlessVoteButtons, extract_corpus_hex_masks() (+26 more)

### Community 93 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 94 - "LoadoutPolicyDto"
Cohesion: 0.29
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 95 - "tas_abilities_tests.rs"
Cohesion: 0.46
Nodes (7): box_tris(), corridor_geom(), floor_quad(), Vec, titania_razorwing_capsule_and_desync_observer(), volt_speed_gauss_rush_and_open_world_vehicle_kinematics(), wukong_cloud_walker_ghost_flight_and_combat_filtering()

### Community 96 - "Iso"
Cohesion: 0.24
Nodes (19): triangulate_region(), Iso, assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform() (+11 more)

### Community 97 - "PredictiveInputArbiter"
Cohesion: 0.11
Nodes (20): FlatInputOwner, is_impulse_aligned(), nonzero_dir3(), PredictiveArbiterInput, PredictiveArbiterOutput, PredictiveInputArbiter, Option, Self (+12 more)

### Community 98 - "wfs3_navmesh_bench.rs"
Cohesion: 0.25
Nodes (17): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), pricer_without_wall_hop(), print_stats_row() (+9 more)

### Community 99 - "minigames.rs"
Cohesion: 0.06
Nodes (54): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+46 more)

### Community 100 - ".eval_p2_carry_to_socket"
Cohesion: 0.38
Nodes (4): is_pickup_for_item(), is_socket_for_item(), Option, CarryItemKind

### Community 102 - "ocr_worker.py"
Cohesion: 0.18
Nodes (21): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+13 more)

### Community 103 - "TypedMissionFlags"
Cohesion: 0.25
Nodes (5): Into, PartialEq, Self, String, TypedMissionFlags

### Community 105 - "capture.rs"
Cohesion: 0.10
Nodes (19): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), find_warframe_window(), gdi_capture_count(), MemDcGuard (+11 more)

### Community 106 - ".new"
Cohesion: 0.27
Nodes (12): drop_shuts_down_cleanly_while_idle_and_while_baking(), empty_geom(), indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks(), NavMeshWorker<D>, parallel_batch_driver_publishes_immediate_player_priority_first_then_full_mission_and_links(), prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot(), Drop, Duration (+4 more)

### Community 107 - "ReplayStore"
Cohesion: 0.18
Nodes (16): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+8 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "types.rs"
Cohesion: 0.22
Nodes (11): ParkourLinkPricer, BorderEdge, CorridorPortal, DynamicCostBox, NavMeshDebugSnapshot, NavMeshPoly, NavMeshQueryBackend, PortalCorridor (+3 more)

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "Option"
Cohesion: 0.18
Nodes (17): build_scene_dump(), collect_dynamic_targets(), current_or_last_replay_id(), ExportWorldJob, parse_hack_mode(), parse_vk_code(), resolve_nav_v2_worker_and_family(), FrameKind (+9 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "start_planner_thread"
Cohesion: 0.27
Nodes (12): directive_slot(), EngineHandles, map_weapon_state(), resolve_route_rebuild_reason(), Arc, JoinHandle, RwLock, sector_id_for_pos() (+4 more)

### Community 117 - "MovementProfile"
Cohesion: 0.25
Nodes (4): parse_profile(), profile_label(), MovementProfile, MoveMode

### Community 118 - "root_cause.rs"
Cohesion: 0.13
Nodes (16): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+8 more)

### Community 121 - "Local3DPath"
Cohesion: 0.28
Nodes (16): compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, first_nonzero_dir_xz(), geom_turn_angle(), initial_corridor_dir_xz(), norm_xz(), project_onto_polyline() (+8 more)

### Community 122 - "offmesh_links.rs"
Cohesion: 0.36
Nodes (14): aerial_caps(), ceiling_y(), classify_and_verify(), combo_risk_margin_s(), price_aerial(), price_parkour_link(), resolve_launch_pitch(), Option (+6 more)

### Community 124 - "evaluate_live_mission"
Cohesion: 0.15
Nodes (13): capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), default_tas_config_disables_operator_and_uses_universal_parkour(), downed_capture_target_during_interact_objective_suppresses_combat(), evaluate_live_mission(), infer_carry_kind(), LiveMissionEval, PlannerPanicGuard (+5 more)

### Community 125 - "nav_v2_world_tests.rs"
Cohesion: 0.21
Nodes (7): build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected(), respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only(), tick_input(), updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh()

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.32
Nodes (3): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 129 - "recast_ffi_tests.rs"
Cohesion: 0.46
Nodes (7): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 130 - "String"
Cohesion: 0.13
Nodes (24): BufWriter, append_only_writer_recovers_after_crash_truncation(), current_git_rev(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint(), dynamic_obstacles_fingerprint(), dynamic_targets_delta_roundtrip_and_clear() (+16 more)

### Community 131 - "Geometry"
Cohesion: 0.06
Nodes (69): blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String, xform_shape_point() (+61 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.14
Nodes (18): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+10 more)

### Community 133 - "DirectorObservation"
Cohesion: 0.43
Nodes (6): is_blocking_pressure_plate(), is_destructible_grate(), is_force_hazard(), is_nearby_console_control(), DirectorObservation, Vec

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.11
Nodes (18): WfBorderEdge, a, b, outward_xz, poly_ref, WfDynamicCostBox, cost_mult, hi (+10 more)

### Community 136 - "FakeBackend"
Cohesion: 0.21
Nodes (8): FakeBackend, indoor_navmesh_link_meta_callback_does_not_deadlock_with_concurrent_writer(), HashMap, LinkCostFn, Mutex, Option, Vec, wall_hop_shaft_connects_21m_side_walled_shaft_and_rejects_overhang_and_open_air()

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 138 - ".with_backend"
Cohesion: 0.31
Nodes (7): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<Win32InputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), B, Default, Self, ttl_expiry_releases_all_and_frees_lease()

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "TelemetrySanitizer"
Cohesion: 0.25
Nodes (3): direct_fallback_path(), Self, TelemetrySanitizer

### Community 141 - "save_locomotion_to_toml"
Cohesion: 0.60
Nodes (5): LocomotionPolicy, Path, Result, save_default_tas_toml(), save_locomotion_to_toml()

### Community 142 - "WfSolidBox"
Cohesion: 0.25
Nodes (8): WfSolidBox, aabb_hi, aabb_lo, axis_x, axis_y, axis_z, center, half

### Community 143 - "Domain Docs"
Cohesion: 0.40
Nodes (4): Before exploring, read these, Domain Docs, Layout, Vocabulary and ADR alignment

### Community 144 - "WfTilePolyMesh"
Cohesion: 0.15
Nodes (18): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_free_tile_polymesh(), wf_polymesh_build_tile_data(), WfTilePolyMesh, agent_height_m (+10 more)

### Community 148 - "IndoorNavMesh"
Cohesion: 0.09
Nodes (15): filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, RwLock, Self (+7 more)

### Community 149 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 150 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (33): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+25 more)

### Community 151 - "WfSolidConvex"
Cohesion: 0.40
Nodes (5): WfSolidConvex, aabb_hi, aabb_lo, plane_count, planes

### Community 157 - "eval_single"
Cohesion: 0.35
Nodes (13): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), extraction_pad_sweeps_after_3s_motionless_hold(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals(), ignores_targets_on_different_floor_or_outside_engage_range() (+5 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.23
Nodes (17): all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight(), kdrive_surface_steering_respects_allow_kdrive_policy_and_hops_small_obstacles(), landscape_sky_and_ground_routes_convert_to_typed_local3d_corridors() (+9 more)

## Knowledge Gaps
- **238 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+233 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **7 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `geometry_audit.rs`, `TelemetrySanitizer`, `IndoorNavMesh`, `tas_combat.rs`, `NavV2Pipeline`, `landscape/mod.rs`, `make_base_input`, `eval_single`, `nav_v2_adapters_tests.rs`, `TasPhysics`, `indoor_navmesh_router_tests.rs`, `nav_v2_vertical_recovery_tests.rs`, `GoalRouter`, `adapters.rs`, `IndoorNavMeshDriver`, `navmesh_overlay.rs`, `generate_parkour_links`, `executor.rs`, `funnel.rs`, `nav_v2_executor_tests.rs`, `triangulate.rs`, `plan_indoor_navmesh_with_dynamics`, `DynamicObstacle`, `replay_3d.rs`, `TileCoord`, `audit_route_3d`, `tas_abilities_tests.rs`, `Iso`, `wfs3_navmesh_bench.rs`, `.new`, `Local3DPath`, `offmesh_links.rs`, `nav_v2_world_tests.rs`?**
  _High betweenness centrality (0.129) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `level_render.rs`, `vertical_recovery.rs`, `String`, `Geometry`, `replay.rs`, `geometry_audit.rs`, `engine.rs`, `NavV2Pipeline`, `make_base_input`, `HazardDetector`, `eval_single`, `TasPhysics`, `indoor_navmesh_router_tests.rs`, `GoalRouter`, `adapters.rs`, `AsyncReplayWriter`, `executor.rs`, `funnel.rs`, `plan_indoor_navmesh_with_dynamics`, `replay_3d.rs`, `audit_route_3d`, `Iso`, `Local3DPath`?**
  _High betweenness centrality (0.049) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `replay.rs` to `String`, `minigames.rs`, `guard_orchestrator_tests.rs`, `replay_inspector.rs`, `geometry_audit.rs`, `hud_waypoint.rs`, `DynamicObstacle`, `replay_3d.rs`, `AsyncReplayWriter`, `engine.rs`, `navmesh_overlay.rs`, `InputLeaseOwner`, `root_cause.rs`, `ReplaySession`, `replay_cmd.rs`?**
  _High betweenness centrality (0.043) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _238 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13352685050798258 - nodes in this community are weakly interconnected._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08691834942932397 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
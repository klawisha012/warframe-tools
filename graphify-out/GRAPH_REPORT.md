# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 157 files · ~306,020 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3729 nodes · 10132 edges · 142 communities (131 shown, 11 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 342 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `6a88f4e3`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- vertical_recovery.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- String
- types.ts
- .default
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
- Local3DPath
- engine.rs
- OverlaySnapshot
- tas_combat.rs
- NavV2Pipeline
- SCurveCameraArbiter
- HazardDetector
- warframe-tas/src/main.rs
- triangulate.rs
- ReplayApp
- TasTelemetry
- TabViews.tsx
- tas_arbiter_combat_tests.rs
- abilities.rs
- TileCoord
- indoor_navmesh_router_tests.rs
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- vitals.rs
- devDependencies
- live.rs
- PreAlignGuard
- replay_cmd.rs
- tas_core_tests.rs
- modal_worker.rs
- compilerOptions
- adapters.rs
- minigames_tests.rs
- AgentState
- AsyncReplayWriter
- TasPhysics
- root_cause.rs
- ReplayStore
- navmesh_overlay.rs
- generate_parkour_links
- UnifiedTasConfig
- input_lease.rs
- GuardWorker
- FakeMem
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- executor.rs
- App.tsx
- guards/mod.rs
- tauri.conf.json
- ARCHITECTURE.md
- Warframe Tools
- SensedEntity
- permissions
- global_input_lease
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- nav_v2_executor_tests.rs
- make_base_input
- dev_api.rs
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- Geometry
- PrecisionArrivalController
- replay_3d.rs
- DirectorObservation
- Process
- PxPerRadCalibrator
- InputLeaseOwner
- eelog.rs
- replay.rs
- WorldBarrierWorker
- wf_recast_shim.cpp
- wfs3_navmesh_bench.rs
- director_tests.rs
- ui_vision.rs
- PhysicsModel
- TasAction
- audit_route_3d
- execute_reload
- PredictiveInputArbiter
- Issue tracker: GitHub
- minigames.rs
- arbiter_scurve.rs
- ocr_worker.py
- Domain Docs
- RgbaFrame
- dispatch_cinematic_skip_key
- test_sig_scanner.py
- Навигация и маршрут на миникарте
- Rust overlay
- ExportTests
- cs2_export.py
- triage-labels.md
- reachability_tests.rs
- entity_dump.py
- ProcessDiscoveryTests
- GuardOrchestrator
- tas_abilities_tests.rs
- tas_arbiter.rs
- plan_indoor_navmesh_with_dynamics
- RcGuard
- .with_backend
- ReplaySession
- physx.rs
- WfQueryFilter
- LoadoutPolicyDto
- wf_recast_shim.h
- WfBakeConfig
- WfOffMeshLink
- GuardContext
- WfSolidBox
- WfTilePolyMesh
- IndoorNavMesh
- WfCorridorPortal
- dxz
- WfSolidConvex
- nav_v2_vertical_recovery_tests.rs
- workers.rs
- eval_single
- nav_v2_adapters_tests.rs

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 176 edges
2. `DynamicObstacle` - 55 edges
3. `DecisionFrame` - 51 edges
4. `Local3DPath` - 50 edges
5. `ReachabilityTable` - 44 edges
6. `IndoorNavMesh` - 41 edges
7. `TileCoord` - 38 edges
8. `SensedEntity` - 37 edges
9. `NavV2Pipeline` - 35 edges
10. `VerticalAndRecoveryController` - 34 edges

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

## Communities (142 total, 11 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.09
Nodes (42): SkillContext, SkillDirective, ActiveClimb, ActiveDrop, ActiveStaticRecovery, compute_wall_separation_dir_xz(), detect_drop_railing(), detect_popup_barrier_vault() (+34 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.09
Nodes (46): execute_raycast(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse, DynamicObstacleDto (+38 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.16
Nodes (14): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+6 more)

### Community 5 - "String"
Cohesion: 0.13
Nodes (24): BufWriter, analyze_frames_detects_stall_hotspot_excluding_kneel(), append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint(), dynamic_obstacles_fingerprint() (+16 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (28): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts(), FrameAbilityToggles (+20 more)

### Community 7 - ".default"
Cohesion: 0.11
Nodes (11): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker, GrineerSolverWorker, HackController, NarmerSolverWorker, Default (+3 more)

### Community 8 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (71): Name, all_types(), AvatarTracker, build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+63 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.15
Nodes (36): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+28 more)

### Community 11 - "KeySequencer"
Cohesion: 0.20
Nodes (3): KeySequencer, Option, Vec

### Community 12 - "ReachabilityTable"
Cohesion: 0.19
Nodes (12): resolve_launch_pitch(), fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default (+4 more)

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.16
Nodes (33): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+25 more)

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
Cohesion: 0.06
Nodes (64): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+56 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.13
Nodes (25): OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, Drop, Into, Mutex, Option (+17 more)

### Community 19 - "Local3DPath"
Cohesion: 0.10
Nodes (20): CorridorRebuildEvent, direct_fallback_path(), GoalRouteInput, GoalRouter, GoalRouteUpdate, plan_navmesh_with_boxes(), polyline_len(), project_polyline() (+12 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (65): build_nav_v2_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), collect_dynamic_targets(), current_or_last_replay_id(), default_tas_config_disables_operator_and_uses_universal_parkour(), directive_slot() (+57 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.17
Nodes (21): FlickState, CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point() (+13 more)

### Community 23 - "NavV2Pipeline"
Cohesion: 0.11
Nodes (10): CompositeNavV2Extension, CompositeNavV2Extension<'a, 'b>, min_dist_xz_to_polyline(), NavV2Pipeline, NavV2TickInput, Default, LocomotionPolicy, Option (+2 more)

### Community 24 - "SCurveCameraArbiter"
Cohesion: 0.16
Nodes (4): CursorModeStepOutput, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 25 - "HazardDetector"
Cohesion: 0.10
Nodes (19): DoorApproachTrack, HazardDetector, HazardTickInput, polyline_intersects_hazard(), B, Option, Self, Vec (+11 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.20
Nodes (11): cli_arg_value(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result (+3 more)

### Community 27 - "triangulate.rs"
Cohesion: 0.05
Nodes (93): c_void, bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData (+85 more)

### Community 28 - "ReplayApp"
Cohesion: 0.13
Nodes (19): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+11 more)

### Community 29 - "TasTelemetry"
Cohesion: 0.36
Nodes (8): resolve_nav_v2_worker_and_family(), FrameKind, VehicleKind, WalkCounters, TasTelemetry, update_action_counters(), WorkerId, InteractiveBarrier

### Community 30 - "TabViews.tsx"
Cohesion: 0.09
Nodes (38): ControlPanel(), FLAT_TABS, NAV_GROUPS, NavGroupDef, NavTabDef, CloseIcon(), CompassIcon(), CrosshairIcon() (+30 more)

### Community 31 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.32
Nodes (4): box_tris(), combat_does_not_shoot_through_balcony_fence_in_coll_geom(), combat_priority_and_non_weapon_mode_suppression(), Vec

### Community 32 - "abilities.rs"
Cohesion: 0.11
Nodes (6): AbilityBuildParams, Default, Self, should_cancel_gauss_rush(), step_kdrive_turn(), wrap_pi()

### Community 33 - "TileCoord"
Cohesion: 0.06
Nodes (56): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+48 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.12
Nodes (35): audit_corridor_clips(), plan_indoor_corridor(), plan_indoor_navmesh(), clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata(), corner_start_separation_rejects_wall_clipping_sep(), cross_tile_wall_hop_shaft_attaches_to_start_tile_across_20m_tile_seam(), FakeBackend, flight_los_shortcuts_open_air_and_respects_walls() (+27 more)

### Community 35 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (81): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+73 more)

### Community 40 - "PreAlignGuard"
Cohesion: 0.25
Nodes (4): PreAlignGuard, Default, Self, StuckGuard

### Community 41 - "replay_cmd.rs"
Cohesion: 0.21
Nodes (21): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+13 more)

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

### Community 46 - "minigames_tests.rs"
Cohesion: 0.24
Nodes (14): default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), console_hacking_worker_routes_by_faction_and_falls_back_auto_to_cipher_on_solver_failure(), console_solver_workers_expose_expected_ids_and_solve_each_faction(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 47 - "AgentState"
Cohesion: 0.15
Nodes (8): DesyncCorrection, DesyncObserver, Option, AgentState, MoveMode, Default, Self, SpeedCalibrator

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (46): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+38 more)

### Community 49 - "TasPhysics"
Cohesion: 0.19
Nodes (11): clear_los_range_m(), step_archwing_6dof(), norm2(), norm3(), Default, Option, Self, Vec (+3 more)

### Community 50 - "root_cause.rs"
Cohesion: 0.20
Nodes (11): ReplayHotspot, aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option (+3 more)

### Community 51 - "ReplayStore"
Cohesion: 0.20
Nodes (15): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+7 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (25): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings (+17 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.17
Nodes (27): aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial(), price_parkour_link() (+19 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.14
Nodes (20): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), Default, LocomotionPolicy, Map (+12 more)

### Community 55 - "input_lease.rs"
Cohesion: 0.11
Nodes (13): InputBackend, InputLeaseManager, key_to_scancode(), KeyIn, MockBackend, MockEvent, MouseIn, RawIn (+5 more)

### Community 56 - "GuardWorker"
Cohesion: 0.12
Nodes (11): GuardWorker, Send, Sync, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard (+3 more)

### Community 58 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 59 - "executor.rs"
Cohesion: 0.11
Nodes (37): polyline_turn_angle_xz(), AheadWindow, angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, first_nonzero_dir_xz(), geom_turn_angle() (+29 more)

### Community 60 - "App.tsx"
Cohesion: 0.20
Nodes (26): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+18 more)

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
Cohesion: 0.11
Nodes (29): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+21 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "global_input_lease"
Cohesion: 0.17
Nodes (22): global_input_lease(), Mutex, append_ocr_log(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_ui_ocr(), LeaseGuard (+14 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.22
Nodes (15): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor(), curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall(), full_parkour_chain_bj_air_roll_dj_90_deg_corner_landing_slide() (+7 more)

### Community 75 - "make_base_input"
Cohesion: 0.22
Nodes (14): PredictiveArbiterInput<'static>, Default, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter(), end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link(), end_to_end_landscape_bridge_routes_open_world_and_triggers_archwing() (+6 more)

### Community 76 - "dev_api.rs"
Cohesion: 0.11
Nodes (38): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+30 more)

### Community 77 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 78 - "Geometry"
Cohesion: 0.19
Nodes (30): d3(), build_segment_metadata(), build_segment_metadata_cached(), crouch_corridor_sweep(), detour_blocking_dynamics(), funnel_portal_corridor(), funnel_walking_run(), FunnelVertex (+22 more)

### Community 79 - "PrecisionArrivalController"
Cohesion: 0.17
Nodes (15): ArrivalDecision, ArrivalInput, ArrivalTargetKind, detect_approach_curb(), effective_interact_radius(), finite3(), horizontal_wall_blocked(), norm3_or() (+7 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.07
Nodes (95): add3(), append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets() (+87 more)

### Community 81 - "DirectorObservation"
Cohesion: 0.14
Nodes (23): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+15 more)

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
Nodes (32): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), EeLogEvent, EeLogParser, EeLogSession, EeLogState, finish_since(), intro_cinematic_retries_skip_with_space_until_stop_or_control_ready() (+24 more)

### Community 87 - "replay.rs"
Cohesion: 0.11
Nodes (42): aggregate_batch(), analyze_frames(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport, current_git_rev() (+34 more)

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.16
Nodes (8): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker, RespawnPit

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.17
Nodes (18): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+10 more)

### Community 90 - "wfs3_navmesh_bench.rs"
Cohesion: 0.27
Nodes (16): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), pricer_without_wall_hop(), print_stats_row() (+8 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.16
Nodes (6): capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.15
Nodes (29): box_at(), analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance(), EndlessVoteButtons, extract_corpus_hex_masks() (+21 more)

### Community 93 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 95 - "audit_route_3d"
Cohesion: 0.40
Nodes (5): audit_route_3d(), OcrLogEntry, pt_aabb_dist(), Option, RouteAuditDto

### Community 96 - "execute_reload"
Cohesion: 0.67
Nodes (3): execute_reload(), ReloadRequest, ReloadResponse

### Community 97 - "PredictiveInputArbiter"
Cohesion: 0.14
Nodes (11): FlatInputOwner, is_impulse_aligned(), nonzero_dir3(), PredictiveArbiterInput, PredictiveArbiterOutput, PredictiveInputArbiter, Option, Self (+3 more)

### Community 98 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 99 - "minigames.rs"
Cohesion: 0.13
Nodes (27): corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin, GrineerStep, HackOutput, HexCandidate (+19 more)

### Community 100 - "arbiter_scurve.rs"
Cohesion: 0.12
Nodes (15): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), pose_basis_from_matrix(), PreAlignDecision, PreAlignGate, PreAlignState, Default (+7 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.18
Nodes (21): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+13 more)

### Community 103 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 105 - "RgbaFrame"
Cohesion: 0.08
Nodes (28): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), find_warframe_window(), gdi_capture_count() (+20 more)

### Community 106 - "dispatch_cinematic_skip_key"
Cohesion: 0.18
Nodes (6): dispatch_cinematic_skip_key(), RecordingBackend, B, F, Mutex, Vec

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 114 - "reachability_tests.rs"
Cohesion: 0.32
Nodes (3): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately()

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 120 - "GuardOrchestrator"
Cohesion: 0.46
Nodes (4): GuardOrchestrator, Box, Self, Vec

### Community 121 - "tas_abilities_tests.rs"
Cohesion: 0.46
Nodes (7): box_tris(), corridor_geom(), floor_quad(), Vec, titania_razorwing_capsule_and_desync_observer(), volt_speed_gauss_rush_and_open_world_vehicle_kinematics(), wukong_cloud_walker_ghost_flight_and_combat_filtering()

### Community 122 - "tas_arbiter.rs"
Cohesion: 0.23
Nodes (8): angular_error_to_dir(), camera_basis_from_matrix(), CameraBasis, compute_ground_wasd(), KeyPhase, pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), transference_gate_confirms_via_fast_pose_without_double_toggle()

### Community 124 - "plan_indoor_navmesh_with_dynamics"
Cohesion: 0.36
Nodes (10): build_dynamic_cost_boxes(), center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh_with_dynamics(), plan_indoor_navmesh_with_pricer(), B, Option, ParkourLinkPricer (+2 more)

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - ".with_backend"
Cohesion: 0.31
Nodes (7): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<Win32InputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), B, Default, Self, ttl_expiry_releases_all_and_frees_lease()

### Community 131 - "physx.rs"
Cohesion: 0.06
Nodes (69): blocks_movement(), is_visual_static(), Item, blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key() (+61 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.14
Nodes (18): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+10 more)

### Community 133 - "LoadoutPolicyDto"
Cohesion: 0.29
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.11
Nodes (18): WfBorderEdge, a, b, outward_xz, poly_ref, WfDynamicCostBox, cost_mult, hi (+10 more)

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 141 - "GuardContext"
Cohesion: 0.22
Nodes (5): GuardContext, Default, Option, GuardVerdict, String

### Community 142 - "WfSolidBox"
Cohesion: 0.25
Nodes (8): WfSolidBox, aabb_hi, aabb_lo, axis_x, axis_y, axis_z, center, half

### Community 144 - "WfTilePolyMesh"
Cohesion: 0.15
Nodes (18): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_free_tile_polymesh(), wf_polymesh_build_tile_data(), WfTilePolyMesh, agent_height_m (+10 more)

### Community 148 - "IndoorNavMesh"
Cohesion: 0.07
Nodes (23): IndoorCorridorQuery, Option, LinkCostFn, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn (+15 more)

### Community 149 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 150 - "dxz"
Cohesion: 0.07
Nodes (34): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+26 more)

### Community 151 - "WfSolidConvex"
Cohesion: 0.40
Nodes (5): WfSolidConvex, aabb_hi, aabb_lo, plane_count, planes

### Community 153 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.13
Nodes (21): seg_walk(), guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing(), hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route() (+13 more)

### Community 157 - "eval_single"
Cohesion: 0.37
Nodes (12): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals(), ignores_targets_on_different_floor_or_outside_engage_range(), inside_interact_radius_releases_keys_when_slow_and_brakes_when_fast() (+4 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.23
Nodes (17): all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight(), kdrive_surface_steering_respects_allow_kdrive_policy_and_hops_small_obstacles(), landscape_sky_and_ground_routes_convert_to_typed_local3d_corridors() (+9 more)

## Knowledge Gaps
- **240 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+235 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `physx.rs`, `geometry_audit.rs`, `Local3DPath`, `IndoorNavMesh`, `tas_combat.rs`, `NavV2Pipeline`, `dxz`, `HazardDetector`, `nav_v2_vertical_recovery_tests.rs`, `triangulate.rs`, `eval_single`, `nav_v2_adapters_tests.rs`, `TileCoord`, `indoor_navmesh_router_tests.rs`, `adapters.rs`, `TasPhysics`, `navmesh_overlay.rs`, `generate_parkour_links`, `executor.rs`, `nav_v2_executor_tests.rs`, `make_base_input`, `PrecisionArrivalController`, `replay_3d.rs`, `wfs3_navmesh_bench.rs`, `audit_route_3d`, `tas_abilities_tests.rs`, `plan_indoor_navmesh_with_dynamics`?**
  _High betweenness centrality (0.126) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `replay.rs` to `level_render.rs`, `vertical_recovery.rs`, `physx.rs`, `String`, `geometry_audit.rs`, `Local3DPath`, `engine.rs`, `IndoorNavMesh`, `NavV2Pipeline`, `HazardDetector`, `triangulate.rs`, `eval_single`, `adapters.rs`, `AsyncReplayWriter`, `TasPhysics`, `executor.rs`, `make_base_input`, `Geometry`, `PrecisionArrivalController`, `replay_3d.rs`, `audit_route_3d`, `plan_indoor_navmesh_with_dynamics`?**
  _High betweenness centrality (0.044) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `replay_3d.rs` to `ReplaySession`, `dev_proto.rs`, `String`, `replay_inspector.rs`, `replay_cmd.rs`, `geometry_audit.rs`, `AsyncReplayWriter`, `root_cause.rs`, `engine.rs`, `navmesh_overlay.rs`, `InputLeaseOwner`, `replay.rs`, `workers.rs`, `TasTelemetry`?**
  _High betweenness centrality (0.043) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _240 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08717948717948718 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
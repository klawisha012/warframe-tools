# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 190 files · ~400,212 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 4434 nodes · 12197 edges · 162 communities (152 shown, 10 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 491 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `5cb0e2d4`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- vertical_recovery.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- DynamicObstacle
- types.ts
- CapabilityModel
- Geometry
- reader.rs
- geometry_audit.rs
- KeySequencer
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- HazardDetector
- capability_reader.rs
- ocr_worker.rs
- GoalRouter
- engine.rs
- OverlaySnapshot
- .default
- NavV2Pipeline
- ReachabilityTable
- plan_local_3d
- warframe-tas/src/main.rs
- ffi.rs
- ReplayApp
- escape.rs
- TabViews.tsx
- TasPlanner
- navmesh_triangulate_tests.rs
- dev_api.rs
- indoor_navmesh_router_tests.rs
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- vitals.rs
- devDependencies
- live.rs
- GuardContext
- EeLogParser
- replay_inspector.rs
- modal_worker.rs
- compilerOptions
- adapters.rs
- nav_v2_executor_tests.rs
- capability_model_tests.rs
- AsyncReplayWriter
- AgentState
- landscape/mod.rs
- DecisionFrame
- navmesh_overlay.rs
- generate_parkour_links
- tas_combat.rs
- matrix_from_yaw_pitch
- GuardWorker
- FakeMem
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- Local3DPath
- api.ts
- PreAlignGuard
- tauri.conf.json
- ARCHITECTURE.md
- Warframe Tools
- SensedEntity
- permissions
- PhysicsModel
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- .default
- plan_mpc
- abilities.rs
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- Viewport3DState
- PrecisionArrivalController
- replay_3d.rs
- DirectorObservation
- Process
- MovementProfile
- InputLeaseOwner
- eelog.rs
- workers.rs
- WorldBarrierWorker
- wf_recast_shim.cpp
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- .default
- root_cause.rs
- .new
- locomotion_workers_tests.rs
- PredictiveInputArbiter
- Issue tracker: GitHub
- minigames.rs
- SCurveCameraArbiter
- ocr_worker.py
- Domain Docs
- RgbaFrame
- TileCoord
- input_lease.rs
- test_sig_scanner.py
- Навигация и маршрут на миникарте
- Rust overlay
- ExportTests
- cs2_export.py
- triage-labels.md
- TasAction
- entity_dump.py
- execute_ui_ocr
- triangulate.rs
- ReplayStore
- ProcessDiscoveryTests
- GuardOrchestrator
- RouteSnapshot
- generate_for_medium
- minigames_tests.rs
- Shared
- replay_cmd.rs
- RcGuard
- tas_core_tests.rs
- tas_arbiter.rs
- AbilityHotkey
- physx.rs
- WfQueryFilter
- eval_single
- LocomotionCtx
- wf_recast_shim.h
- wfs3_navmesh_bench.rs
- WfBakeConfig
- nav_v2_world_tests.rs
- WfOffMeshLink
- ReplayWriter
- .with_backend
- WfSolidBox
- state.rs
- WfTilePolyMesh
- telemetry.rs
- OpenItem
- IndoorNavMesh
- WfCorridorPortal
- dispatch_cinematic_skip_key
- WfSolidConvex
- plan_indoor_navmesh_with_dynamics
- navigation_corridor_tests.rs
- director/mod.rs
- tas_abilities_tests.rs
- App.tsx
- nav_v2_adapters_tests.rs
- LoadoutPolicyDto
- recast_ffi_tests.rs
- .eval_p2_carry_to_socket
- replay.rs

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 217 edges
2. `DynamicObstacle` - 74 edges
3. `TasAction` - 61 edges
4. `AgentState` - 56 edges
5. `TasWorldRef` - 55 edges
6. `Local3DPath` - 55 edges
7. `ReachabilityTable` - 53 edges
8. `DecisionFrame` - 52 edges
9. `plan_mpc()` - 49 edges
10. `TasPlanner` - 47 edges

## Surprising Connections (you probably didn't know these)
- `indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks()` --calls--> `plan_indoor_corridor()`  [INFERRED]
  apps/warframe-tas/src/runtime/navmesh_worker.rs → crates/wf_spatial/src/navmesh/corridor.rs
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `start_arbiter_thread()` --calls--> `angular_error_to_dir()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_arbiter_thread()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_planner_thread()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs

## Import Cycles
- 2-file cycle: `crates/wf_autopilot/src/lib.rs -> crates/wf_autopilot/src/movement_core.rs -> crates/wf_autopilot/src/lib.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`

## Communities (162 total, 10 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.09
Nodes (43): seg_aabb_hit(), norm_xz_or(), SkillContext, SkillDirective, ActiveClimb, ActiveDrop, ActiveStaticRecovery, compute_wall_separation_dir_xz() (+35 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.09
Nodes (49): execute_raycast(), execute_reload(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse (+41 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "DynamicObstacle"
Cohesion: 0.17
Nodes (32): combo_risk_margin_s(), corner_clearance_with_dynamics(), corridor_hits_blocking_dynamic(), greedy_string_pull(), greedy_string_pull_narrow_lanes(), has_floor_along_walk(), heuristic_s(), lateral_wall_clearance() (+24 more)

### Community 6 - "types.ts"
Cohesion: 0.08
Nodes (25): LocomotionTab(), FrameAbilityToggles, FrameKind, FrameSourceMode, FrameToggleField, frameToToggleField(), frameToTuneKey(), FrameTuneKey (+17 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.12
Nodes (12): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+4 more)

### Community 8 - "Geometry"
Cohesion: 0.20
Nodes (30): plan_navmesh_with_boxes(), d3(), build_segment_metadata(), build_segment_metadata_cached(), crouch_corridor_sweep(), detour_blocking_dynamics(), funnel_portal_corridor(), funnel_walking_run() (+22 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): Name, all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture (+65 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.15
Nodes (36): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+28 more)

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

### Community 16 - "HazardDetector"
Cohesion: 0.16
Nodes (12): DoorApproachTrack, HazardDetector, HazardTickInput, polyline_intersects_hazard(), B, Option, Self, Vec (+4 more)

### Community 17 - "capability_reader.rs"
Cohesion: 0.05
Nodes (64): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+56 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.13
Nodes (25): OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, Drop, Into, Mutex, Option (+17 more)

### Community 19 - "GoalRouter"
Cohesion: 0.10
Nodes (17): CorridorRebuildEvent, direct_fallback_path(), GoalRouteInput, GoalRouter, GoalRouteUpdate, polyline_len(), project_polyline(), RebuildEventCounts (+9 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (76): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), build_nav_v2_replay_records(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), collect_dynamic_targets(), current_or_last_replay_id() (+68 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.23
Nodes (16): ControlPanelProps, NavTabDef, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps, NumericTuneField, ObjectsTabProps (+8 more)

### Community 22 - ".default"
Cohesion: 0.11
Nodes (11): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, CorpusSolverWorker, GrineerSolverWorker, HackController, NarmerSolverWorker, Default (+3 more)

### Community 23 - "NavV2Pipeline"
Cohesion: 0.11
Nodes (9): CompositeNavV2Extension, CompositeNavV2Extension<'a, 'b>, min_dist_xz_to_polyline(), NavV2Pipeline, Default, LocomotionPolicy, Option, Self (+1 more)

### Community 24 - "ReachabilityTable"
Cohesion: 0.20
Nodes (11): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+3 more)

### Community 25 - "plan_local_3d"
Cohesion: 0.14
Nodes (31): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), inspect_recent_traps(), load_wfs3(), pure_warframe_r45_ukko_suite(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf (+23 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.20
Nodes (11): cli_arg_value(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result (+3 more)

### Community 27 - "ffi.rs"
Cohesion: 0.08
Nodes (30): c_void, bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData (+22 more)

### Community 28 - "ReplayApp"
Cohesion: 0.14
Nodes (19): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+11 more)

### Community 29 - "escape.rs"
Cohesion: 0.09
Nodes (32): airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint(), doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject (+24 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.10
Nodes (32): FLAT_TABS, NAV_GROUPS, NavGroupDef, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon(), IconProps (+24 more)

### Community 31 - "TasPlanner"
Cohesion: 0.09
Nodes (34): air_field_does_not_thrash_near_local_goal(), ballistic_action_dir_xz(), ballistic_grounded_mismatch(), ballistic_mpc_commits_while_sprint_re_evaluates_each_tick(), ballistic_wall_hit(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), commitment_duration_s(), ControlDirective (+26 more)

### Community 32 - "navmesh_triangulate_tests.rs"
Cohesion: 0.24
Nodes (18): triangulate_region(), assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform(), quat_y() (+10 more)

### Community 33 - "dev_api.rs"
Cohesion: 0.12
Nodes (30): apply_ctrl(), apply_tune_patch(), build_objects(), build_trace_events(), build_trace_report(), build_trace_summary(), build_tune_map(), build_world() (+22 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.10
Nodes (40): IndoorCorridorQuery, plan_indoor_corridor(), plan_indoor_corridor_with_cfg(), Option, LinkCostFn, plan_indoor_navmesh(), StraightPathStep, clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata() (+32 more)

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
Nodes (82): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+74 more)

### Community 40 - "GuardContext"
Cohesion: 0.22
Nodes (5): GuardContext, Default, Option, GuardVerdict, String

### Community 41 - "EeLogParser"
Cohesion: 0.16
Nodes (14): EeLogEvent, EeLogParser, EeLogState, finish_since(), intro_cinematic_retries_skip_with_space_until_stop_or_control_ready(), MissionOutcome, parse_u32_after_ci(), parser_emits_control_ready_endless_rotations_and_bounty_stages() (+6 more)

### Community 42 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (28): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+20 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "adapters.rs"
Cohesion: 0.09
Nodes (27): AbilityTrigger, any_frame_ability_allowed(), flight_capsule_clear(), FlightFollowCorridor, FlightFollowDecision, FlightKind, landscape_route_to_corridor(), LandscapeBridgeUpdate (+19 more)

### Community 46 - "nav_v2_executor_tests.rs"
Cohesion: 0.09
Nodes (34): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor(), curb_step_auto_hop_fires_at_0_25_s_on_1m_step_and_not_on_full_wall(), full_parkour_chain_bj_air_roll_dj_90_deg_corner_landing_slide() (+26 more)

### Community 47 - "capability_model_tests.rs"
Cohesion: 0.12
Nodes (8): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (47): AtomicU32, TraceSample, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+39 more)

### Community 49 - "AgentState"
Cohesion: 0.06
Nodes (55): AbilityBuildParams, clear_los_range_m(), find_wormhole_target(), AirField, Default, should_cancel_gauss_rush(), step_archwing_6dof(), step_kdrive_turn() (+47 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (34): should_use_sky_field(), AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack (+26 more)

### Community 51 - "DecisionFrame"
Cohesion: 0.22
Nodes (23): add3(), append_player_geometry(), append_ribbon_segment(), compute_camera_vp(), cross3(), desired_follow_geometry(), dir_from_yaw_pitch(), dot3() (+15 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (25): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings (+17 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.16
Nodes (29): aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial(), price_parkour_link() (+21 more)

### Community 54 - "tas_combat.rs"
Cohesion: 0.07
Nodes (41): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), Default, LocomotionPolicy, Map (+33 more)

### Community 55 - "matrix_from_yaw_pitch"
Cohesion: 0.05
Nodes (63): matrix_from_yaw_pitch(), ballistic_commitment_aborts_immediately_on_close_block_and_wall_hit(), ballistic_commitment_aborts_on_medium_grounded_mismatch_and_interact_stop_shift(), ballistic_parkour_commits_across_50ms_ticks_until_window_expires(), close_combat_triggers_350ms_post_combat_settle_window(), default_input(), disallow_operator_masks_heuristic_in_operator_and_blocks_transference_and_scan5(), elevator_ride_holds_position_inside_cabin_without_drifting_out() (+55 more)

### Community 56 - "GuardWorker"
Cohesion: 0.09
Nodes (13): GuardWorker, Send, Sync, BallisticArcGuard, RespawnPitGuard, AttachGuard, CinematicGuard, DesyncGuard (+5 more)

### Community 58 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 59 - "Local3DPath"
Cohesion: 0.11
Nodes (36): AheadWindow, angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, first_nonzero_dir_xz(), geom_turn_angle(), initial_corridor_dir_xz() (+28 more)

### Community 60 - "api.ts"
Cohesion: 0.26
Nodes (22): buildDaemonBaseUrl(), fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeStateResponse(), normalizeTuneResponse() (+14 more)

### Community 61 - "PreAlignGuard"
Cohesion: 0.22
Nodes (4): PreAlignGuard, Default, Self, StuckGuard

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.06
Nodes (24): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences (+16 more)

### Community 64 - "Warframe Tools"
Cohesion: 0.25
Nodes (7): 1. Модель мира и геометрия, 2. Навигация и поиск пути, 3. Архитектура воркеров и оркестрация, 4. Движение, физика и управление, 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, Warframe Tools

### Community 65 - "SensedEntity"
Cohesion: 0.13
Nodes (27): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+19 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "PhysicsModel"
Cohesion: 0.15
Nodes (13): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+5 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 75 - "plan_mpc"
Cohesion: 0.19
Nodes (16): plan_mpc(), adaptive_tapered_beam_expands_to_depth_3_on_elevated_balcony_with_railing(), adaptive_tapered_beam_soft_budget_zero_only_aborts_d2_and_preserves_depth_2(), adaptive_tapered_beam_stays_at_depth_2_on_flat_hallway(), adaptive_tapered_beam_triggers_on_chasm_and_setup_actions(), ballistic_carry_horizon_suppresses_flat_bullet_jump_before_corner_and_narrowing(), extraction_curb_with_back_wall_high_speed_scale_must_not_retreat_or_reject_escape(), plan_mpc_approaches_downed_interact_stop_directly_without_orbiting() (+8 more)

### Community 76 - "abilities.rs"
Cohesion: 0.11
Nodes (4): DesyncCorrection, DesyncObserver, Option, wrap_pi()

### Community 77 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 78 - "Viewport3DState"
Cohesion: 0.12
Nodes (19): build_level_buffers(), CameraMode, CollisionDisplay, draw_3d_hud_overlay(), draw_dynamic_target_labels(), height_ramp_rgb(), invert_mat4(), project_to_screen() (+11 more)

### Community 79 - "PrecisionArrivalController"
Cohesion: 0.16
Nodes (15): ArrivalDecision, ArrivalInput, ArrivalTargetKind, detect_approach_curb(), effective_interact_radius(), finite3(), horizontal_wall_blocked(), norm3_or() (+7 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.20
Nodes (30): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets(), append_dynamic_targets_emits_geometry_for_npcs_and_combat_target() (+22 more)

### Community 81 - "DirectorObservation"
Cohesion: 0.21
Nodes (11): DirectorConfig, DirectorDecision, DirectorObservation, MissionDirector, ModalAction, nearest(), RawAtom, Default (+3 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "MovementProfile"
Cohesion: 0.09
Nodes (13): dot3(), LandscapeGuidance, NavigationCorridor, normalize3(), RespawnPit, Option, Self, Vec (+5 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.23
Nodes (4): InputLeaseManager<B>, Duration, Instant, InputLeaseOwner

### Community 86 - "eelog.rs"
Cohesion: 0.17
Nodes (19): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), eelog_reopen_detects_file_replacement_even_when_new_file_is_larger(), EeLogSession, latest_state(), ready(), Arc, File (+11 more)

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.21
Nodes (7): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.17
Nodes (18): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+10 more)

### Community 90 - "launcher_worker.rs"
Cohesion: 0.17
Nodes (13): classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result (+5 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.15
Nodes (7): bounty_tier_slot_norm(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.15
Nodes (29): box_at(), analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance(), EndlessVoteButtons, extract_corpus_hex_masks() (+21 more)

### Community 93 - ".default"
Cohesion: 0.22
Nodes (8): brake_double_jump_not_penalized_as_horizontal_parkour_impulse_near_interact(), door_leaf_and_narrow_doorway_suppress_parkour_impulses_at_d0_and_d1(), fly_through_doorway_prefers_bullet_jump_while_interact_stop_brakes(), Self, suppress_ballistic_impulse_blocks_jumps_during_post_combat_settle(), thin_doorframe_prefers_controlled_sprint_over_bullet_jump(), vertical_balcony_climb_preserved_despite_tight_passage(), wall_margin_penalty_prefers_centered_corridor_over_wall_skimming()

### Community 94 - "root_cause.rs"
Cohesion: 0.20
Nodes (11): ReplayHotspot, aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option (+3 more)

### Community 95 - ".new"
Cohesion: 0.16
Nodes (17): camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), ceiling_cut_filters_geometry_above_player_plus_height(), compute_camera_vp_handles_all_three_modes(), GlRenderer, mul_mat4_vec4(), pick_at_screen_pos_hits_shape_and_misses_empty_space(), ribbon_builder_handles_normal_vertical_and_degenerate_segments(), Context (+9 more)

### Community 96 - "locomotion_workers_tests.rs"
Cohesion: 0.31
Nodes (12): archwing_and_sharkwing_6dof_workers_contract(), base_indoor_ctx(), base_landscape_ctx(), coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources(), coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing(), gauss_modifier_holds_key_1_and_cancels_before_sharp_turn(), kdrive_worker_turns_jumps_and_dismounts_near_cave(), operator_worker_contract_entry_exit_and_void_sling() (+4 more)

### Community 97 - "PredictiveInputArbiter"
Cohesion: 0.13
Nodes (13): FlatInputOwner, is_impulse_aligned(), nonzero_dir3(), PredictiveArbiterInput, PredictiveArbiterInput<'static>, PredictiveArbiterOutput, PredictiveInputArbiter, Default (+5 more)

### Community 98 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 99 - "minigames.rs"
Cohesion: 0.13
Nodes (27): corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin, GrineerStep, HackOutput, HexCandidate (+19 more)

### Community 100 - "SCurveCameraArbiter"
Cohesion: 0.08
Nodes (21): PlannerDirective, CursorModeStepOutput, dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), pose_basis_from_matrix(), PreAlignDecision, PreAlignGate (+13 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.18
Nodes (21): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+13 more)

### Community 103 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 105 - "RgbaFrame"
Cohesion: 0.08
Nodes (28): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), find_warframe_window(), gdi_capture_count() (+20 more)

### Community 106 - "TileCoord"
Cohesion: 0.06
Nodes (55): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+47 more)

### Community 107 - "input_lease.rs"
Cohesion: 0.11
Nodes (13): InputBackend, InputLeaseManager, key_to_scancode(), KeyIn, MockBackend, MockEvent, MouseIn, RawIn (+5 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 114 - "TasAction"
Cohesion: 0.11
Nodes (20): CommitmentState, detect_grounded(), is_escape_plan(), is_horizontal_escape(), MovementCore, MovementTickDirective, MovementTickInput, LocomotionPolicy (+12 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "execute_ui_ocr"
Cohesion: 0.18
Nodes (17): append_ocr_log(), audit_route_3d(), execute_ui_ocr(), ocr_logging_writes_png_and_appends_ok_and_error_jsonl_records(), ocr_triplet_names(), OcrLogEntry, prune_old_ocr_triplets(), prune_old_ocr_triplets_removes_oldest_calls_and_preserves_jsonl_and_other_files() (+9 more)

### Community 117 - "triangulate.rs"
Cohesion: 0.29
Nodes (31): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+23 more)

### Community 118 - "ReplayStore"
Cohesion: 0.17
Nodes (15): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+7 more)

### Community 120 - "GuardOrchestrator"
Cohesion: 0.46
Nodes (4): GuardOrchestrator, Box, Self, Vec

### Community 121 - "RouteSnapshot"
Cohesion: 0.18
Nodes (11): extract_events(), LoadedReplay, merge_timeline_and_incidents(), nearest_point_on_route(), nearest_point_on_route_projects_onto_segments(), ReplaySession, RouteSnapshot, Option (+3 more)

### Community 122 - "generate_for_medium"
Cohesion: 0.11
Nodes (32): allows_operator_profile(), approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked(), default_parkour_reachability(), generate_for_medium(), operator_slings_along_l_corridor_and_air_skips_head_on_wall_hop(), pm_dodge_drains_on_long_hall_while_short_room_keeps_ground_roll(), carry_horizon_separates_roll_6_5m_and_bj_13m_bands(), corridor_hazard_in_band() (+24 more)

### Community 123 - "minigames_tests.rs"
Cohesion: 0.24
Nodes (14): default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), console_hacking_worker_routes_by_faction_and_falls_back_auto_to_cipher_on_solver_failure(), console_solver_workers_expose_expected_ids_and_solve_each_faction(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 124 - "Shared"
Cohesion: 0.23
Nodes (17): global_input_lease(), Mutex, build_route(), build_state(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_screenshot() (+9 more)

### Community 125 - "replay_cmd.rs"
Cohesion: 0.21
Nodes (21): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+13 more)

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - "tas_core_tests.rs"
Cohesion: 0.16
Nodes (17): dynamic_edge_penalty(), air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), door_leaves_and_pillars_respect_dynamic_edge_penalties(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d() (+9 more)

### Community 129 - "tas_arbiter.rs"
Cohesion: 0.12
Nodes (25): ability_scan(), action_ground_dir_xz(), allow_operator_defaults_false_and_toggles(), angular_error_to_dir(), ArbiterTickInput, base_tick(), calm_move_dir(), camera_basis_from_matrix() (+17 more)

### Community 130 - "AbilityHotkey"
Cohesion: 0.14
Nodes (7): Option, AbilityHotkey, Option, Option, Option, Option, Option

### Community 131 - "physx.rs"
Cohesion: 0.06
Nodes (70): Item, blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String (+62 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.14
Nodes (18): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+10 more)

### Community 133 - "eval_single"
Cohesion: 0.33
Nodes (13): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals(), ignores_targets_on_different_floor_or_outside_engage_range(), inside_interact_radius_releases_keys_when_slow_and_brakes_when_fast() (+5 more)

### Community 134 - "LocomotionCtx"
Cohesion: 0.03
Nodes (47): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, ArchwingWorker (+39 more)

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.11
Nodes (18): WfBorderEdge, a, b, outward_xz, poly_ref, WfDynamicCostBox, cost_mult, hi (+10 more)

### Community 136 - "wfs3_navmesh_bench.rs"
Cohesion: 0.27
Nodes (17): bench_indoor_navmesh_candidate(), bench_local_3d_baseline(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), pricer_without_wall_hop() (+9 more)

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 138 - "nav_v2_world_tests.rs"
Cohesion: 0.23
Nodes (7): build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected(), respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only(), tick_input(), updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh()

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "ReplayWriter"
Cohesion: 0.25
Nodes (4): BufWriter, ReplayWriter, File, Instant

### Community 141 - ".with_backend"
Cohesion: 0.31
Nodes (7): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<Win32InputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), B, Default, Self, ttl_expiry_releases_all_and_frees_lease()

### Community 142 - "WfSolidBox"
Cohesion: 0.25
Nodes (8): WfSolidBox, aabb_hi, aabb_lo, axis_x, axis_y, axis_z, center, half

### Community 143 - "state.rs"
Cohesion: 0.29
Nodes (3): Default, Self, SpeedCalibrator

### Community 144 - "WfTilePolyMesh"
Cohesion: 0.15
Nodes (18): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_free_tile_polymesh(), wf_polymesh_build_tile_data(), WfTilePolyMesh, agent_height_m (+10 more)

### Community 146 - "telemetry.rs"
Cohesion: 0.29
Nodes (6): ArcProbe, InteractiveBarrierKind, ManeuverCandidate, Option, String, Vec

### Community 147 - "OpenItem"
Cohesion: 0.25
Nodes (7): OpenItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 148 - "IndoorNavMesh"
Cohesion: 0.07
Nodes (25): filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, ParkourLinkPricer, RwLock (+17 more)

### Community 149 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 150 - "dispatch_cinematic_skip_key"
Cohesion: 0.18
Nodes (6): dispatch_cinematic_skip_key(), RecordingBackend, B, F, Mutex, Vec

### Community 151 - "WfSolidConvex"
Cohesion: 0.40
Nodes (5): WfSolidConvex, aabb_hi, aabb_lo, plane_count, planes

### Community 152 - "plan_indoor_navmesh_with_dynamics"
Cohesion: 0.36
Nodes (10): build_dynamic_cost_boxes(), center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh_with_dynamics(), plan_indoor_navmesh_with_pricer(), B, Option, ParkourLinkPricer (+2 more)

### Community 153 - "navigation_corridor_tests.rs"
Cohesion: 0.60
Nodes (3): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall()

### Community 154 - "director/mod.rs"
Cohesion: 0.23
Nodes (8): chase_atom(), hold_atom(), interact_atom(), Into, PartialEq, Self, String, TypedMissionFlags

### Community 155 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 156 - "App.tsx"
Cohesion: 0.18
Nodes (14): DEFAULT_DAEMON_PORT, POLL_INTERVAL_MS, AppProps, readStoredPort(), ControlPanel(), formatLocomotionLabel(), HudBadge(), HudBadgeProps (+6 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.23
Nodes (17): all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight(), kdrive_surface_steering_respects_allow_kdrive_policy_and_hops_small_obstacles(), landscape_sky_and_ground_routes_convert_to_typed_local3d_corridors() (+9 more)

### Community 161 - "LoadoutPolicyDto"
Cohesion: 0.29
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 163 - "recast_ffi_tests.rs"
Cohesion: 0.46
Nodes (7): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 164 - ".eval_p2_carry_to_socket"
Cohesion: 0.40
Nodes (3): is_socket_for_item(), Option, CarryItemKind

### Community 166 - "replay.rs"
Cohesion: 0.11
Nodes (52): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), append_only_writer_recovers_after_crash_truncation() (+44 more)

## Knowledge Gaps
- **236 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+231 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `physx.rs`, `eval_single`, `DynamicObstacle`, `wfs3_navmesh_bench.rs`, `nav_v2_world_tests.rs`, `geometry_audit.rs`, `HudWaypointStabilizer`, `GoalRouter`, `IndoorNavMesh`, `plan_indoor_navmesh_with_dynamics`, `plan_local_3d`, `navigation_corridor_tests.rs`, `tas_abilities_tests.rs`, `escape.rs`, `nav_v2_adapters_tests.rs`, `navmesh_triangulate_tests.rs`, `indoor_navmesh_router_tests.rs`, `adapters.rs`, `nav_v2_executor_tests.rs`, `capability_model_tests.rs`, `AgentState`, `landscape/mod.rs`, `DecisionFrame`, `navmesh_overlay.rs`, `generate_parkour_links`, `tas_combat.rs`, `matrix_from_yaw_pitch`, `Local3DPath`, `Viewport3DState`, `PrecisionArrivalController`, `replay_3d.rs`, `MovementProfile`, `TileCoord`, `execute_ui_ocr`, `triangulate.rs`, `generate_for_medium`?**
  _High betweenness centrality (0.131) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `DecisionFrame` to `dev_proto.rs`, `DynamicObstacle`, `replay.rs`, `LocomotionCtx`, `replay_inspector.rs`, `geometry_audit.rs`, `Viewport3DState`, `replay_3d.rs`, `AsyncReplayWriter`, `telemetry.rs`, `engine.rs`, `navmesh_overlay.rs`, `InputLeaseOwner`, `RouteSnapshot`, `replay_cmd.rs`, `root_cause.rs`?**
  _High betweenness centrality (0.057) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `tas_core_tests.rs`, `vertical_recovery.rs`, `level_render.rs`, `physx.rs`, `eval_single`, `Geometry`, `geometry_audit.rs`, `HazardDetector`, `GoalRouter`, `engine.rs`, `plan_indoor_navmesh_with_dynamics`, `plan_local_3d`, `TasPlanner`, `indoor_navmesh_router_tests.rs`, `replay.rs`, `adapters.rs`, `AsyncReplayWriter`, `AgentState`, `DecisionFrame`, `matrix_from_yaw_pitch`, `Local3DPath`, `PrecisionArrivalController`, `replay_3d.rs`, `MovementProfile`, `execute_ui_ocr`, `generate_for_medium`?**
  _High betweenness centrality (0.054) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _236 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08955223880597014 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
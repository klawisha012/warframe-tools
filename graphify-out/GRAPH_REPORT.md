# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 190 files · ~399,741 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 4433 nodes · 12191 edges · 167 communities (155 shown, 12 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 491 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `a0b4caee`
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
- Option
- contracts.rs
- ocr_worker.rs
- HazardDetector
- engine.rs
- OverlaySnapshot
- tas_combat.rs
- NavV2Pipeline
- ReachabilityTable
- plan_local_3d
- warframe-tas/src/main.rs
- ffi.rs
- audit_route_3d
- escape.rs
- TabViews.tsx
- TasPlanner
- Iso
- dev_api.rs
- indoor_navmesh_router_tests.rs
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- vitals.rs
- devDependencies
- live.rs
- GuardContext
- EeLogParser
- String
- modal_worker.rs
- compilerOptions
- adapters.rs
- nav_v2_vertical_recovery_tests.rs
- capability_model_tests.rs
- AsyncReplayWriter
- AgentState
- landscape/mod.rs
- SCurveCameraArbiter
- navmesh_overlay.rs
- generate_parkour_links
- UnifiedTasConfig
- matrix_from_yaw_pitch
- GuardWorker
- FakeMem
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- SkillDirective
- App.tsx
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
- AbilityBuildParams
- plan_mpc
- abilities.rs
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- start_planner_thread
- PrecisionArrivalController
- replay_3d.rs
- MissionDirector
- Process
- MovementProfile
- InputLeaseOwner
- eelog.rs
- workers.rs
- DirectorObservation
- wf_recast_shim.cpp
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- TasAction
- root_cause.rs
- Local3DPath
- locomotion_workers_tests.rs
- PredictiveInputArbiter
- Issue tracker: GitHub
- minigames.rs
- arbiter_scurve.rs
- ocr_worker.py
- Domain Docs
- capture.rs
- navmesh_worker.rs
- input_lease.rs
- test_sig_scanner.py
- Навигация и маршрут на миникарте
- Rust overlay
- ExportTests
- cs2_export.py
- triage-labels.md
- MovementCore
- entity_dump.py
- global_input_lease
- triangulate.rs
- capability_reader.rs
- ProcessDiscoveryTests
- GuardOrchestrator
- types.rs
- generate_for_medium
- SceneDump
- CapabilitySnapshot
- replay_cmd.rs
- RcGuard
- tas_core_tests.rs
- tas_arbiter.rs
- tas_arbiter_combat_tests.rs
- physx.rs
- WfQueryFilter
- movement_core_tests.rs
- LocomotionCtx
- wf_recast_shim.h
- wfs3_navmesh_bench.rs
- WfBakeConfig
- WfOffMeshLink
- IndoorNavMeshDriver
- .with_backend
- WfSolidBox
- eval_single
- WfTilePolyMesh
- ReplayStore
- OpenItem
- IndoorNavMesh
- WfCorridorPortal
- dispatch_cinematic_skip_key
- WfSolidConvex
- plan_indoor_navmesh_with_dynamics
- InteractiveMarker
- director/mod.rs
- tas_abilities_tests.rs
- RgbaFrame
- .apply_field
- nav_v2_adapters_tests.rs
- PxPerRadCalibrator
- navigation_corridor_tests.rs
- LoadoutPolicyDto
- dynamic_edge_penalty
- recast_ffi_tests.rs
- .eval_p2_carry_to_socket
- execute_reload
- replay.rs
- .default

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 217 edges
2. `DynamicObstacle` - 74 edges
3. `TasAction` - 61 edges
4. `AgentState` - 56 edges
5. `TasWorldRef` - 55 edges
6. `Local3DPath` - 54 edges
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
- `start_arbiter_thread()` --calls--> `compute_ground_wasd()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs

## Import Cycles
- 2-file cycle: `crates/wf_autopilot/src/lib.rs -> crates/wf_autopilot/src/movement_core.rs -> crates/wf_autopilot/src/lib.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`

## Communities (167 total, 12 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.08
Nodes (56): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+48 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.09
Nodes (43): seg_aabb_hit(), norm_xz_or(), SkillContext, ActiveClimb, ActiveDrop, ActiveStaticRecovery, compute_wall_separation_dir_xz(), detect_drop_railing() (+35 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.09
Nodes (46): execute_raycast(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse, DynamicObstacleDto (+38 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "DynamicObstacle"
Cohesion: 0.17
Nodes (32): combo_risk_margin_s(), corner_clearance_with_dynamics(), corridor_hits_blocking_dynamic(), greedy_string_pull(), greedy_string_pull_narrow_lanes(), has_floor_along_walk(), heuristic_s(), lateral_wall_clearance() (+24 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (28): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts(), FrameAbilityToggles (+20 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.22
Nodes (9): CapabilityModel, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy, String (+1 more)

### Community 8 - "Geometry"
Cohesion: 0.19
Nodes (30): plan_navmesh_with_boxes(), d3(), build_segment_metadata(), build_segment_metadata_cached(), crouch_corridor_sweep(), detour_blocking_dynamics(), funnel_portal_corridor(), funnel_walking_run() (+22 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (70): all_types(), AvatarTracker, build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static(), capture_with() (+62 more)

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

### Community 16 - "Option"
Cohesion: 0.11
Nodes (27): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), build_nav_v2_replay_records(), build_replay_records(), build_scene_dump(), current_or_last_replay_id(), ExportWorldJob, nav_v2_bj_reject(), parse_hack_mode() (+19 more)

### Community 17 - "contracts.rs"
Cohesion: 0.11
Nodes (17): FrameAbilityToggles, FrameKind, FrameSourceMode, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames() (+9 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.13
Nodes (25): OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, Drop, Into, Mutex, Option (+17 more)

### Community 19 - "HazardDetector"
Cohesion: 0.05
Nodes (36): CorridorRebuildEvent, direct_fallback_path(), GoalRouteInput, GoalRouter, GoalRouteUpdate, polyline_len(), project_polyline(), RebuildEventCounts (+28 more)

### Community 20 - "engine.rs"
Cohesion: 0.08
Nodes (24): load_config_toml(), locomotion_toml_save_and_load_roundtrip_preserves_other_keys(), planner_panic_guard_finalizes_replay_and_flags_panic(), PlannerPanicGuard, profile_label(), release_all(), release_all_hardware_immediate(), request_shutdown() (+16 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "NavV2Pipeline"
Cohesion: 0.11
Nodes (9): CompositeNavV2Extension, CompositeNavV2Extension<'a, 'b>, min_dist_xz_to_polyline(), NavV2Pipeline, Default, LocomotionPolicy, Option, Self (+1 more)

### Community 24 - "ReachabilityTable"
Cohesion: 0.19
Nodes (11): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+3 more)

### Community 25 - "plan_local_3d"
Cohesion: 0.14
Nodes (31): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), inspect_recent_traps(), load_wfs3(), pure_warframe_r45_ukko_suite(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf (+23 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.20
Nodes (11): cli_arg_value(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result (+3 more)

### Community 27 - "ffi.rs"
Cohesion: 0.08
Nodes (32): c_void, bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData (+24 more)

### Community 28 - "audit_route_3d"
Cohesion: 0.40
Nodes (5): audit_route_3d(), OcrLogEntry, pt_aabb_dist(), Option, RouteAuditDto

### Community 29 - "escape.rs"
Cohesion: 0.09
Nodes (32): airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint(), doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject (+24 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.09
Nodes (37): FLAT_TABS, NAV_GROUPS, NavGroupDef, NavTabDef, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon() (+29 more)

### Community 31 - "TasPlanner"
Cohesion: 0.09
Nodes (37): air_field_does_not_thrash_near_local_goal(), ballistic_action_dir_xz(), ballistic_mpc_commits_while_sprint_re_evaluates_each_tick(), ballistic_wall_hit(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), CommitmentState, CorridorRebuildReason, dist_to_polyline() (+29 more)

### Community 32 - "Iso"
Cohesion: 0.24
Nodes (19): triangulate_region(), Iso, assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform() (+11 more)

### Community 33 - "dev_api.rs"
Cohesion: 0.11
Nodes (38): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+30 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.11
Nodes (38): IndoorCorridorQuery, plan_indoor_corridor(), plan_indoor_corridor_with_cfg(), Option, plan_indoor_navmesh(), clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata(), corner_start_separation_rejects_wall_clipping_sep(), cross_tile_wall_hop_shaft_attaches_to_start_tile_across_20m_tile_seam() (+30 more)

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
Cohesion: 0.18
Nodes (14): EeLogEvent, EeLogParser, EeLogState, finish_since(), intro_cinematic_retries_skip_with_space_until_stop_or_control_ready(), MissionOutcome, parse_u32_after_ci(), parser_emits_control_ready_endless_rotations_and_bounty_stages() (+6 more)

### Community 42 - "String"
Cohesion: 0.16
Nodes (20): BufWriter, analyze_replay_dir(), append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_targets_delta_roundtrip_and_clear(), FinishContext (+12 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (27): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+19 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "adapters.rs"
Cohesion: 0.08
Nodes (26): should_use_sky_field(), AbilityTrigger, any_frame_ability_allowed(), flight_capsule_clear(), FlightFollowCorridor, FlightFollowDecision, FlightKind, landscape_route_to_corridor() (+18 more)

### Community 46 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.15
Nodes (19): seg_walk(), guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing(), hazard_recovery_escalates_locked_door_without_wall_banging_and_releases_on_alternate_route() (+11 more)

### Community 47 - "capability_model_tests.rs"
Cohesion: 0.12
Nodes (8): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.07
Nodes (32): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+24 more)

### Community 49 - "AgentState"
Cohesion: 0.08
Nodes (22): clear_los_range_m(), step_archwing_6dof(), step_kdrive_turn(), Option, WorkerAction, Option, Option, Option (+14 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (33): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+25 more)

### Community 51 - "SCurveCameraArbiter"
Cohesion: 0.12
Nodes (9): CursorModeStepOutput, pose_basis_from_matrix(), Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, ControlDirective, Default (+1 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (25): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings (+17 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.15
Nodes (29): aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial(), price_parkour_link() (+21 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.15
Nodes (19): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), Default, LocomotionPolicy, Map, Path (+11 more)

### Community 55 - "matrix_from_yaw_pitch"
Cohesion: 0.07
Nodes (49): matrix_from_yaw_pitch(), build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger() (+41 more)

### Community 56 - "GuardWorker"
Cohesion: 0.12
Nodes (11): GuardWorker, Send, Sync, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard (+3 more)

### Community 58 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 59 - "SkillDirective"
Cohesion: 0.14
Nodes (21): AheadWindow, compensate_dj_momentum(), compute_look_and_preturn(), detect_curb_step(), dir3_from_xz_pitch(), dot2(), floor_distance_below(), NoopSkillExtension (+13 more)

### Community 60 - "App.tsx"
Cohesion: 0.19
Nodes (27): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+19 more)

### Community 61 - "PreAlignGuard"
Cohesion: 0.14
Nodes (6): BallisticArcGuard, PreAlignGuard, RespawnPitGuard, Default, Self, StuckGuard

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
Cohesion: 0.16
Nodes (23): is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_objective(), is_elevator_panel() (+15 more)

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

### Community 74 - "AbilityBuildParams"
Cohesion: 0.10
Nodes (24): AbilityBuildParams, find_wormhole_target(), AirField, Default, Option, Self, NavV2TickInput, norm2() (+16 more)

### Community 75 - "plan_mpc"
Cohesion: 0.19
Nodes (16): plan_mpc(), adaptive_tapered_beam_expands_to_depth_3_on_elevated_balcony_with_railing(), adaptive_tapered_beam_soft_budget_zero_only_aborts_d2_and_preserves_depth_2(), adaptive_tapered_beam_stays_at_depth_2_on_flat_hallway(), adaptive_tapered_beam_triggers_on_chasm_and_setup_actions(), ballistic_carry_horizon_suppresses_flat_bullet_jump_before_corner_and_narrowing(), extraction_curb_with_back_wall_high_speed_scale_must_not_retreat_or_reject_escape(), plan_mpc_approaches_downed_interact_stop_directly_without_orbiting() (+8 more)

### Community 76 - "abilities.rs"
Cohesion: 0.12
Nodes (3): DesyncCorrection, DesyncObserver, wrap_pi()

### Community 77 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 78 - "start_planner_thread"
Cohesion: 0.24
Nodes (13): collect_dynamic_targets(), directive_slot(), EngineHandles, map_weapon_state(), PlannerDirective, resolve_route_rebuild_reason(), Arc, JoinHandle (+5 more)

### Community 79 - "PrecisionArrivalController"
Cohesion: 0.15
Nodes (15): ArrivalDecision, ArrivalInput, ArrivalTargetKind, detect_approach_curb(), effective_interact_radius(), finite3(), horizontal_wall_blocked(), norm3_or() (+7 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.05
Nodes (107): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+99 more)

### Community 81 - "MissionDirector"
Cohesion: 0.19
Nodes (10): DirectorConfig, DirectorDecision, MissionDirector, ModalAction, nearest(), RawAtom, Default, F (+2 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "MovementProfile"
Cohesion: 0.09
Nodes (12): dot3(), LandscapeGuidance, NavigationCorridor, normalize3(), Option, Self, Vec, segment_travel_time_s() (+4 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.23
Nodes (4): InputLeaseManager<B>, Duration, Instant, InputLeaseOwner

### Community 86 - "eelog.rs"
Cohesion: 0.17
Nodes (18): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), EeLogSession, latest_state(), ready(), Arc, File, Instant (+10 more)

### Community 88 - "DirectorObservation"
Cohesion: 0.16
Nodes (12): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker, is_blocking_pressure_plate() (+4 more)

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.17
Nodes (18): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+10 more)

### Community 90 - "launcher_worker.rs"
Cohesion: 0.14
Nodes (16): box_at(), classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick (+8 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.15
Nodes (7): bounty_tier_slot_norm(), capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.17
Nodes (26): analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_corpus_hex_masks_and_solve_across_16x9_and_21x9() (+18 more)

### Community 93 - "TasAction"
Cohesion: 0.07
Nodes (41): should_cancel_gauss_rush(), ballistic_grounded_mismatch(), commitment_duration_s(), is_committable_ballistic(), action_dir_xz(), action_dt(), action_matches_prev(), BeamNode (+33 more)

### Community 94 - "root_cause.rs"
Cohesion: 0.20
Nodes (11): ReplayHotspot, aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option (+3 more)

### Community 95 - "Local3DPath"
Cohesion: 0.29
Nodes (16): polyline_turn_angle_xz(), angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, first_nonzero_dir_xz(), geom_turn_angle(), norm_xz() (+8 more)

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
Cohesion: 0.06
Nodes (52): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+44 more)

### Community 100 - "arbiter_scurve.rs"
Cohesion: 0.13
Nodes (12): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Option, Self (+4 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.18
Nodes (21): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+13 more)

### Community 103 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 105 - "capture.rs"
Cohesion: 0.12
Nodes (16): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), gdi_capture_count(), MemDcGuard, Drop (+8 more)

### Community 106 - "navmesh_worker.rs"
Cohesion: 0.06
Nodes (62): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+54 more)

### Community 107 - "input_lease.rs"
Cohesion: 0.12
Nodes (9): InputBackend, KeyIn, MockBackend, MockEvent, MouseIn, RawIn, Send, Win32InputBackend (+1 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 114 - "MovementCore"
Cohesion: 0.23
Nodes (9): detect_grounded(), is_escape_plan(), is_horizontal_escape(), MovementCore, MovementTickDirective, MovementTickInput, LocomotionPolicy, Option (+1 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "global_input_lease"
Cohesion: 0.17
Nodes (22): global_input_lease(), Mutex, append_ocr_log(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_ui_ocr(), LeaseGuard (+14 more)

### Community 117 - "triangulate.rs"
Cohesion: 0.31
Nodes (30): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+22 more)

### Community 118 - "capability_reader.rs"
Cohesion: 0.26
Nodes (22): classifies_all_six_warframes_and_generic_fallback(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), detects_carryable_attachment_and_nullifier_bubble_proximity(), dist3(), hierarchy_matches_any() (+14 more)

### Community 120 - "GuardOrchestrator"
Cohesion: 0.46
Nodes (4): GuardOrchestrator, Box, Self, Vec

### Community 121 - "types.rs"
Cohesion: 0.20
Nodes (9): ParkourLinkPricer, DynamicCostBox, NavMeshDebugSnapshot, NavMeshPoly, NavMeshQueryBackend, PortalCorridor, Send, Sync (+1 more)

### Community 122 - "generate_for_medium"
Cohesion: 0.14
Nodes (28): default_parkour_reachability(), generate_for_medium(), carry_horizon_separates_roll_6_5m_and_bj_13m_bands(), corridor_hazard_in_band(), CorridorSafetyEnvelope, door_leaf_threshold_is_consistent_between_envelope_generators_and_mpc(), dynamic_obstacle_ahead(), interact_stop_precision_threshold_is_consistent_at_14_5m_and_beyond() (+20 more)

### Community 123 - "SceneDump"
Cohesion: 0.23
Nodes (12): binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), Fn, Option, Path, Result, Self, String, Vec (+4 more)

### Community 124 - "CapabilitySnapshot"
Cohesion: 0.16
Nodes (6): CapabilityQuery, Option, Self, default_capability_snapshot(), CapabilitySnapshot, VehicleKind

### Community 125 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (22): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+14 more)

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - "tas_core_tests.rs"
Cohesion: 0.17
Nodes (16): active_void_sling_locks_vertical_aim_against_next_tick_jitter(), air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator() (+8 more)

### Community 129 - "tas_arbiter.rs"
Cohesion: 0.14
Nodes (25): ability_scan(), action_ground_dir_xz(), allow_operator_defaults_false_and_toggles(), angular_error_to_dir(), ArbiterTickInput, base_tick(), calm_move_dir(), camera_basis_from_matrix() (+17 more)

### Community 130 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.23
Nodes (13): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_does_not_shoot_through_balcony_fence_in_coll_geom(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), exterminate_objective_npc_uses_sustained_360_priority_tracking_and_fires(), ground_wasd_rotates_with_sideways_camera() (+5 more)

### Community 131 - "physx.rs"
Cohesion: 0.06
Nodes (71): blocks_movement(), is_visual_static(), Item, blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key() (+63 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.14
Nodes (18): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+10 more)

### Community 133 - "movement_core_tests.rs"
Cohesion: 0.25
Nodes (15): ballistic_commitment_aborts_immediately_on_close_block_and_wall_hit(), ballistic_commitment_aborts_on_medium_grounded_mismatch_and_interact_stop_shift(), ballistic_parkour_commits_across_50ms_ticks_until_window_expires(), close_combat_triggers_350ms_post_combat_settle_window(), default_input(), disallow_operator_masks_heuristic_in_operator_and_blocks_transference_and_scan5(), elevator_ride_holds_position_inside_cabin_without_drifting_out(), horizontal_escape_triggers_600ms_post_escape_impulse_suppression() (+7 more)

### Community 134 - "LocomotionCtx"
Cohesion: 0.03
Nodes (49): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, ArchwingWorker (+41 more)

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.11
Nodes (18): WfBorderEdge, a, b, outward_xz, poly_ref, WfDynamicCostBox, cost_mult, hi (+10 more)

### Community 136 - "wfs3_navmesh_bench.rs"
Cohesion: 0.29
Nodes (16): bench_indoor_navmesh_candidate(), bench_local_3d_baseline(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), pricer_without_wall_hop() (+8 more)

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "IndoorNavMeshDriver"
Cohesion: 0.20
Nodes (6): IndoorNavMeshDriver, Arc, Default, Option, Self, Vec

### Community 141 - ".with_backend"
Cohesion: 0.31
Nodes (7): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<Win32InputBackend>, priority_preemption_releases_all_keys_on_owner_switch(), B, Default, Self, ttl_expiry_releases_all_and_frees_lease()

### Community 142 - "WfSolidBox"
Cohesion: 0.25
Nodes (8): WfSolidBox, aabb_hi, aabb_lo, axis_x, axis_y, axis_z, center, half

### Community 143 - "eval_single"
Cohesion: 0.33
Nodes (13): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals(), ignores_targets_on_different_floor_or_outside_engage_range(), inside_interact_radius_releases_keys_when_slow_and_brakes_when_fast() (+5 more)

### Community 144 - "WfTilePolyMesh"
Cohesion: 0.15
Nodes (18): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_free_tile_polymesh(), wf_polymesh_build_tile_data(), WfTilePolyMesh, agent_height_m (+10 more)

### Community 146 - "ReplayStore"
Cohesion: 0.15
Nodes (18): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+10 more)

### Community 147 - "OpenItem"
Cohesion: 0.25
Nodes (7): OpenItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 148 - "IndoorNavMesh"
Cohesion: 0.10
Nodes (18): filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, RwLock, Self (+10 more)

### Community 149 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 150 - "dispatch_cinematic_skip_key"
Cohesion: 0.14
Nodes (10): dispatch_cinematic_skip_key(), RecordingBackend, B, F, Mutex, Vec, InputLeaseManager, key_to_scancode() (+2 more)

### Community 151 - "WfSolidConvex"
Cohesion: 0.40
Nodes (5): WfSolidConvex, aabb_hi, aabb_lo, plane_count, planes

### Community 152 - "plan_indoor_navmesh_with_dynamics"
Cohesion: 0.36
Nodes (10): build_dynamic_cost_boxes(), center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh_with_dynamics(), plan_indoor_navmesh_with_pricer(), B, Option, ParkourLinkPricer (+2 more)

### Community 153 - "InteractiveMarker"
Cohesion: 0.33
Nodes (11): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities(), RwLock (+3 more)

### Community 154 - "director/mod.rs"
Cohesion: 0.19
Nodes (10): chase_atom(), hold_atom(), interact_atom(), Into, PartialEq, Self, String, TypedMissionFlags (+2 more)

### Community 155 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 156 - "RgbaFrame"
Cohesion: 0.20
Nodes (12): capture_client_roi(), find_warframe_window(), NormRect, rgba_frame_to_rgb_image_preserves_channels(), RgbaFrame, Option, Self, paint_disc_vh() (+4 more)

### Community 158 - "nav_v2_adapters_tests.rs"
Cohesion: 0.23
Nodes (17): all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight(), kdrive_surface_steering_respects_allow_kdrive_policy_and_hops_small_obstacles(), landscape_sky_and_ground_routes_convert_to_typed_local3d_corridors() (+9 more)

### Community 160 - "navigation_corridor_tests.rs"
Cohesion: 0.60
Nodes (3): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall()

### Community 161 - "LoadoutPolicyDto"
Cohesion: 0.29
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 163 - "recast_ffi_tests.rs"
Cohesion: 0.46
Nodes (7): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent()

### Community 164 - ".eval_p2_carry_to_socket"
Cohesion: 0.40
Nodes (3): is_socket_for_item(), Option, CarryItemKind

### Community 165 - "execute_reload"
Cohesion: 0.67
Nodes (3): execute_reload(), ReloadRequest, ReloadResponse

### Community 166 - "replay.rs"
Cohesion: 0.10
Nodes (46): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir_with_geometry(), BatchReport, current_git_rev() (+38 more)

### Community 167 - ".default"
Cohesion: 0.18
Nodes (13): capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), default_tas_config_disables_operator_and_uses_universal_parkour(), downed_capture_target_during_interact_objective_suppresses_combat(), evaluate_live_mission(), infer_carry_kind(), LiveMissionEval, Default (+5 more)

## Knowledge Gaps
- **236 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+231 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **12 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `physx.rs`, `movement_core_tests.rs`, `DynamicObstacle`, `wfs3_navmesh_bench.rs`, `geometry_audit.rs`, `IndoorNavMeshDriver`, `HudWaypointStabilizer`, `eval_single`, `HazardDetector`, `IndoorNavMesh`, `tas_combat.rs`, `plan_indoor_navmesh_with_dynamics`, `plan_local_3d`, `tas_abilities_tests.rs`, `audit_route_3d`, `escape.rs`, `nav_v2_adapters_tests.rs`, `navigation_corridor_tests.rs`, `Iso`, `indoor_navmesh_router_tests.rs`, `adapters.rs`, `capability_model_tests.rs`, `AgentState`, `landscape/mod.rs`, `navmesh_overlay.rs`, `generate_parkour_links`, `matrix_from_yaw_pitch`, `SkillDirective`, `AbilityBuildParams`, `PrecisionArrivalController`, `replay_3d.rs`, `MovementProfile`, `TasAction`, `Local3DPath`, `navmesh_worker.rs`, `triangulate.rs`, `generate_for_medium`?**
  _High betweenness centrality (0.139) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `level_render.rs`, `vertical_recovery.rs`, `physx.rs`, `Geometry`, `geometry_audit.rs`, `eval_single`, `Option`, `HazardDetector`, `plan_indoor_navmesh_with_dynamics`, `plan_local_3d`, `audit_route_3d`, `TasPlanner`, `Iso`, `dynamic_edge_penalty`, `indoor_navmesh_router_tests.rs`, `replay.rs`, `adapters.rs`, `AgentState`, `matrix_from_yaw_pitch`, `SkillDirective`, `AbilityBuildParams`, `PrecisionArrivalController`, `replay_3d.rs`, `MovementProfile`, `Local3DPath`, `generate_for_medium`, `SceneDump`?**
  _High betweenness centrality (0.052) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `replay.rs` to `level_render.rs`, `dev_proto.rs`, `DynamicObstacle`, `LocomotionCtx`, `geometry_audit.rs`, `String`, `Option`, `replay_3d.rs`, `AsyncReplayWriter`, `navmesh_overlay.rs`, `InputLeaseOwner`, `director/mod.rs`, `replay_cmd.rs`, `root_cause.rs`, `TasPlanner`?**
  _High betweenness centrality (0.050) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _236 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08360360360360361 - nodes in this community are weakly interconnected._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09090909090909091 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
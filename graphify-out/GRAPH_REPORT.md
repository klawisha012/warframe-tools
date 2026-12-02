# Graph Report - warframe-tools  (2026-12-02)

## Corpus Check
- 107 files · ~209,654 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2476 nodes · 6771 edges · 101 communities (94 shown, 7 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 185 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `337ba326`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- AirField
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- Self
- Geometry
- types.ts
- KeySequencer
- SCurveCameraArbiter
- reader.rs
- DynamicObstacle
- TasAction
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- tas_arbiter.rs
- dev_api.rs
- Rust overlay
- engine.rs
- landscape/mod.rs
- replay.rs
- replay_3d.rs
- String
- 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`)
- warframe-tas/src/main.rs
- HeightMapGrid
- AsyncReplayWriter
- escape.rs
- contracts.rs
- CapabilityModel
- plan_mpc
- replay_inspector.rs
- abilities.rs
- OpenItem
- vitals.rs
- devDependencies
- live.rs
- replay_cmd.rs
- 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`)
- MovementProfile
- capability_reader.rs
- compilerOptions
- tas_combat.rs
- TasPlanner
- AStarNode
- arbiter_scurve.rs
- TasWorldRef
- Self
- tas_core_tests.rs
- plan_local_3d
- DecisionFrame
- Object
- root_cause.rs
- minigames_tests.rs
- FakeMem
- src-tauri/src/lib.rs
- .new
- ReplaySession
- execute_run
- tauri.conf.json
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)
- LocomotionStateDto
- permissions
- TerrainSkyRouter
- world_shims.rs
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- capability_model_tests.rs
- .default
- tas_arbiter_combat_tests.rs
- eelog.rs
- triage-labels.md
- Глоссарий понятий и алгоритмов `warframe-tools`
- CapabilitySnapshot
- Process
- scurve_arbiter_tests.rs
- Domain Docs
- PhysicsModel
- RgbaFrame
- capture_client_roi
- director/mod.rs
- minigames.rs
- ui_vision.rs
- 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`)
- test_sig_scanner.py
- 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`)
- ExportTests
- cs2_export.py
- entity_dump.py
- ProcessDiscoveryTests

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 83 edges
2. `DecisionFrame` - 43 edges
3. `plan_mpc()` - 39 edges
4. `TasPlanner` - 38 edges
5. `TasAction` - 36 edges
6. `DynamicObstacle` - 34 edges
7. `SensedEntity` - 33 edges
8. `TasWorldRef` - 32 edges
9. `draw_3d_viewport()` - 30 edges
10. `MovementProfile` - 30 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `run_elapsed()` --references--> `RunResponse`  [EXTRACTED]
  apps/wf-dev/src/compare.rs → crates/wf_proto/src/dev_proto.rs
- `dyn_obs_near()` --references--> `DecisionFrame`  [EXTRACTED]
  apps/wf-dev/src/replay_cmd.rs → crates/wf_replay/src/replay.rs
- `handle_replay_audit()` --calls--> `audit_replay_dir()`  [INFERRED]
  apps/wf-dev/src/replay_geo.rs → crates/wf_replay/src/geometry_audit.rs
- `handle_replay_raycast()` --calls--> `raycast_replay()`  [INFERRED]
  apps/wf-dev/src/replay_geo.rs → crates/wf_replay/src/geometry_audit.rs

## Import Cycles
- None detected.

## Communities (101 total, 7 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "AirField"
Cohesion: 0.11
Nodes (14): AirField, dot3(), dynamic_edge_penalty(), LandscapeGuidance, normalize3(), Option, Self, Vec (+6 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.10
Nodes (44): execute_raycast(), execute_reload(), BallisticProfileDto, CameraArbiterDto, cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), default_layer(), DumpRequest, DumpResponse (+36 more)

### Community 4 - "Self"
Cohesion: 0.29
Nodes (7): build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), inv_scale_point(), LandscapeGeometryBuilder, Self, Vec, topology_classifier_distinguishes_heightfield_and_open_span_from_indoor_clusters()

### Community 5 - "Geometry"
Cohesion: 0.07
Nodes (63): xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box(), conj() (+55 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (45): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchState(), normalizeStateResponse(), POLL_INTERVAL_MS, postCtrl(), postTune(), App() (+37 more)

### Community 7 - "KeySequencer"
Cohesion: 0.23
Nodes (3): compute_ground_wasd(), KeySequencer, Vec

### Community 8 - "SCurveCameraArbiter"
Cohesion: 0.13
Nodes (7): CursorModeStepOutput, pose_basis_from_matrix(), Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, CursorMode

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "DynamicObstacle"
Cohesion: 0.15
Nodes (32): RouteWallClip, audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), box_tris(), ClearanceAcc, ClearanceCounts, d3() (+24 more)

### Community 11 - "TasAction"
Cohesion: 0.14
Nodes (15): find_wormhole_target(), Option, commitment_duration_s(), generate(), Vec, generate(), Vec, PlanContext (+7 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.23
Nodes (7): HudWaypointConfig, HudWaypointStabilizer, is_reversed(), Default, Option, Self, StabilizedWaypoint

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (33): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+25 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "tas_arbiter.rs"
Cohesion: 0.20
Nodes (18): PlannerDirective, ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix() (+10 more)

### Community 18 - "dev_api.rs"
Cohesion: 0.10
Nodes (52): apply_tune_patch(), audit_route_3d(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+44 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (69): build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg(), default_tas_config_disables_operator_and_uses_universal_parkour() (+61 more)

### Community 21 - "landscape/mod.rs"
Cohesion: 0.17
Nodes (11): CaveTransitionDetector, detect_world_topology(), GroundTrack, has_terrain_heightfield(), LandscapeLocomotion, LandscapeZone, lookahead_along_polyline(), MacroLandscapeRoute (+3 more)

### Community 22 - "replay.rs"
Cohesion: 0.13
Nodes (25): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), BatchReport, current_git_rev(), d3_pos() (+17 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.05
Nodes (102): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+94 more)

### Community 24 - "String"
Cohesion: 0.15
Nodes (17): BufWriter, analyze_replay_dir(), analyze_replay_dir_with_geometry(), FinishContext, ReplayEntry, ReplayMeta, replays_root(), ReplayStore (+9 more)

### Community 25 - "1. Модель мира и геометрия (`wf_spatial`, `wf_mem`)"
Cohesion: 0.17
Nodes (12): 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`), 3D Spatial Sector (`sec_X_Z`) — `[Используется]`, Dynamic Obstacle (Динамическое препятствие) — `[Используется]`, HeightField (Карта высот) — `[Используется]`, Interactive Barrier (Интерактивный барьер) — `[Используется]`, Respawn Pit (Яма респавна) — `[Используется]`, Sight Geometry (Геометрия видимости) — `[Используется]`, Static World Collision (Статическая коллизия мира, `Geometry`, `WFG2`) — `[Используется]` (+4 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.38
Nodes (5): cli_arg_value(), main(), Option, String, spawn_hotkeys()

### Community 27 - "HeightMapGrid"
Cohesion: 0.19
Nodes (9): find_forward_cave_portal(), HeightMapGrid, nominal_surface_y(), overhead_ceiling_clearance(), Option, terrain_sky_router_routes_3_2km_across_140m_ridge_and_avoids_cliffs_and_deep_lake(), d3(), dxz() (+1 more)

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (46): AtomicU32, Box, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+38 more)

### Community 29 - "escape.rs"
Cohesion: 0.11
Nodes (24): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject, LandingTargetKind (+16 more)

### Community 30 - "contracts.rs"
Cohesion: 0.11
Nodes (16): FrameAbilityToggles, FrameKind, FrameSourceMode, HackFaction, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames(), locomotion_policy_effective_frame_and_ability_gating() (+8 more)

### Community 31 - "CapabilityModel"
Cohesion: 0.12
Nodes (12): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, Default, LocomotionPolicy, Option (+4 more)

### Community 32 - "plan_mpc"
Cohesion: 0.12
Nodes (24): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, chasm_penalty(), is_near_combat(), mode_family(), plan_mpc() (+16 more)

### Community 33 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 34 - "abilities.rs"
Cohesion: 0.11
Nodes (3): DesyncCorrection, DesyncObserver, State

### Community 35 - "OpenItem"
Cohesion: 0.29
Nodes (7): OpenItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (80): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+72 more)

### Community 40 - "replay_cmd.rs"
Cohesion: 0.12
Nodes (32): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+24 more)

### Community 41 - "2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`)"
Cohesion: 0.29
Nodes (7): 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`), AirField (Локальное 3D-поле следования по полилинии, `wf_autopilot::air_field`) — `[Используется]`, Hierarchical Pathfinding (HPA*), MacroCorridor & MacroCorridorLock, Corridor-First Optimizer, Any-Angle Path (Funnel), Three-Tier Planner, Multi-Stop TSP Route, Parkour/Off-Mesh Links — `[Удалено]`, HUD Waypoint Pipeline (`HudDoorwayWaypoint`, `wf_mem::hud_waypoint`) — `[Используется]`, Local 3D PhysX Router (`plan_local_3d`, `HudWaypointLocal3D`) — `[Используется]`, SkyRayField (Поле лучей открытого мира) — `[Используется]`, TerrainSkyRouter & CaveTransitionDetector (`wf_spatial::landscape`) — `[Используется]`

### Community 42 - "MovementProfile"
Cohesion: 0.09
Nodes (23): TasConfig, AbilityBuildParams, Default, Self, should_cancel_gauss_rush(), gauss_needs_pre_turn_cancel(), interact_penalty(), terminal_buff_credit() (+15 more)

### Community 43 - "capability_reader.rs"
Cohesion: 0.23
Nodes (25): classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), detects_carryable_attachment_and_nullifier_bubble_proximity(), dist3() (+17 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "tas_combat.rs"
Cohesion: 0.18
Nodes (19): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+11 more)

### Community 46 - "TasPlanner"
Cohesion: 0.10
Nodes (27): RespawnPit, air_field_does_not_thrash_near_local_goal(), CommitmentState, ControlDirective, dist_to_polyline(), distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), dynamics_signature() (+19 more)

### Community 47 - "AStarNode"
Cohesion: 0.28
Nodes (6): AStarNode, Eq, Ord, Ordering, PartialEq, PartialOrd

### Community 48 - "arbiter_scurve.rs"
Cohesion: 0.14
Nodes (13): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Option, Self (+5 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.16
Nodes (15): clear_los_range_m(), step_archwing_6dof(), step_kdrive_turn(), wrap_pi(), step_mpc_branch(), norm2(), norm3(), Default (+7 more)

### Community 50 - "Self"
Cohesion: 0.40
Nodes (3): Default, Self, TuneParams

### Community 51 - "tas_core_tests.rs"
Cohesion: 0.17
Nodes (16): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), door_leaves_and_pillars_respect_dynamic_edge_penalties(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator() (+8 more)

### Community 52 - "plan_local_3d"
Cohesion: 0.15
Nodes (25): audit_corridor_clips(), has_floor_along_walk(), Local3DConfig, Local3DPath, NodeInfo, plan_local_3d(), point_in_aabb(), reconstruct() (+17 more)

### Community 53 - "DecisionFrame"
Cohesion: 0.26
Nodes (15): DecisionFrame, dir_size_bytes(), extract_events(), load_frames_only(), load_incidents(), load_incidents_and_merge_timeline_preserve_chronological_order(), LoadedReplay, merge_timeline_and_incidents() (+7 more)

### Community 54 - "Object"
Cohesion: 0.18
Nodes (15): obj(), is_selected(), label(), Name, Object, project(), Rarity, Arc (+7 more)

### Community 55 - "root_cause.rs"
Cohesion: 0.22
Nodes (10): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+2 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 58 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 59 - ".new"
Cohesion: 0.33
Nodes (9): append_only_writer_recovers_after_crash_truncation(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_obstacles_fingerprint(), load_rejects_legacy_single_wfscene_file_and_supports_seek_and_events_in_wfs3_run(), read_frames_stream_recovers_legacy_stuck_route_versions(), Self, temp_store_dir() (+1 more)

### Community 61 - "execute_run"
Cohesion: 0.40
Nodes (5): apply_ctrl(), execute_run(), CtrlRequest, RunRequest, RunResponse

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.29
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 64 - "3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)"
Cohesion: 0.17
Nodes (12): 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`), Ballistic Arc Check (Баллистическая проверка дуги) — `[Используется]`, Camera Arbiter & S-Curve Steering (`TasArbiter`, `SCurveArbiter`) — `[Используется]`, Capability Model & Frame Abilities (`capabilities`, `abilities`) — `[Используется]`, Escape Maneuvers (`wf_autopilot::escape`) — `[Используется]`, Landing Slide (Подкат при приземлении) — `[Используется]`, Locomotion Medium & Medium Planners (`planners/{ground,air,operator,water_flight}`) — `[Используется]`, Locomotion Policy (Политика локомоции) — `[Используется]` (+4 more)

### Community 65 - "LocomotionStateDto"
Cohesion: 0.50
Nodes (4): LocomotionStateDto, FrameKind, LocomotionPolicy, VehicleKind

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "TerrainSkyRouter"
Cohesion: 0.25
Nodes (3): LandscapeConfig, SyntheticLandscape, TerrainSkyRouter

### Community 68 - "world_shims.rs"
Cohesion: 0.29
Nodes (7): blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "capability_model_tests.rs"
Cohesion: 0.13
Nodes (7): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 76 - ".default"
Cohesion: 0.28
Nodes (3): PxPerRadCalibrator, Default, Self

### Community 77 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.25
Nodes (11): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation(), revive_and_capture_interact_gates() (+3 more)

### Community 78 - "eelog.rs"
Cohesion: 0.09
Nodes (29): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+21 more)

### Community 80 - "Глоссарий понятий и алгоритмов `warframe-tools`"
Cohesion: 0.33
Nodes (5): 4. Бой, директор миссий и компьютерное зрение (`wf_autopilot`, `warframe-tas`), Combat System (`tas_combat`, `WeaponSlot`, `LoadoutPolicy`) — `[Используется]`, MissionDirector (`wf_autopilot::director`) — `[Используется]`, UI Vision & OCR Launcher (`apps/warframe-tas/src/ui_vision.rs`) — `[Используется]`, Глоссарий понятий и алгоритмов `warframe-tools`

### Community 81 - "CapabilitySnapshot"
Cohesion: 0.36
Nodes (10): cap_cell(), default_capability_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities(), RwLock (+2 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "scurve_arbiter_tests.rs"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 92 - "RgbaFrame"
Cohesion: 0.19
Nodes (20): analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_narmer_observation(), find_warframe_window() (+12 more)

### Community 94 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.08
Nodes (48): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+40 more)

### Community 99 - "minigames.rs"
Cohesion: 0.13
Nodes (27): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin (+19 more)

### Community 105 - "ui_vision.rs"
Cohesion: 0.20
Nodes (14): BitmapInfoHeader, edit_distance(), find_ui_label(), gdi_capture_count(), normalize_ui_token(), ocr_scan_image_path(), OcrTextBox, poll_modal_vision_is_zero_cost_when_modal_is_none() (+6 more)

### Community 107 - "5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`)"
Cohesion: 0.25
Nodes (8): 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`), ArcSlot (`runtime/arc_slot.rs`) — `[Используется]`, AsyncTileCache (`wf_mem::cache`, `runtime/tile_cache.rs`, `~/.warframe-tools/tiles`) — `[Удалено]`, Dev HTTP API (`tas/dev_api.rs`, `wf_proto`, `wf-dev`, `wf-overlay`) — `[Используется]`, EE.log Parser (`runtime/eelog.rs`) — `[Используется]`, Focus Guard (`tas/engine.rs`) — `[Используется]`, Memory Reader & Signature Scanner (`wf_mem::reader`, `offsets.rs`, `tools/dumper`) — `[Используется]`, `wf-overlay` (Web-оверлей управления) — `[Используется]`

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`)"
Cohesion: 0.25
Nodes (8): 2D Map Renderer (`wf_replay::map_render`, `wf-replay::replay_2d`, `/map`, `WFS1`/`WFS2`/`.wfscene`) — `[Удалено]`, 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`), Attach Gap (Разрыв подключения) — `[Используется]`, Decision Frame (Кадр решения) — `[Используется]`, Gameplay Time (Игровое время) — `[Используется]`, Run Replay (`WFR1` / `WFS3`, `AsyncReplayWriter`) — `[Используется]`, Stall Hotspot (Очаг застревания) — `[Используется]`, `wf-replay` (3D-просмотрщик прогонов) — `[Используется]`

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

## Knowledge Gaps
- **149 isolated node(s):** `MouseIn`, `KeyIn`, `MouseData`, `KeyData`, `WinRect` (+144 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **7 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `plan_mpc`, `AirField`, `level_render.rs`, `TerrainSkyRouter`, `Self`, `DynamicObstacle`, `capability_model_tests.rs`, `tas_combat.rs`, `TasPlanner`, `TasWorldRef`, `dev_api.rs`, `plan_local_3d`, `landscape/mod.rs`, `replay_3d.rs`, `HeightMapGrid`, `escape.rs`?**
  _High betweenness centrality (0.066) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `level_render.rs`, `AirField`, `Geometry`, `TasPlanner`, `TasWorldRef`, `dev_api.rs`, `engine.rs`, `DecisionFrame`, `replay.rs`, `plan_local_3d`, `replay_3d.rs`, `.new`, `AsyncReplayWriter`?**
  _High betweenness centrality (0.050) - this node is a cross-community bridge._
- **Why does `TasPlanner` connect `TasPlanner` to `plan_mpc`, `director/mod.rs`, `AirField`, `TerrainSkyRouter`, `MovementProfile`, `TasAction`, `HudWaypointStabilizer`, `TasWorldRef`, `engine.rs`, `landscape/mod.rs`, `plan_local_3d`, `escape.rs`, `CapabilityModel`?**
  _High betweenness centrality (0.046) - this node is a cross-community bridge._
- **Are the 20 inferred relationships involving `plan_mpc()` (e.g. with `.plan_step_dt_inner()` and `clear_los_range_m()`) actually correct?**
  _`plan_mpc()` has 20 INFERRED edges - model-reasoned connections that need verification._
- **What connects `MouseIn`, `KeyIn`, `MouseData` to the rest of the system?**
  _149 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13352685050798258 - nodes in this community are weakly interconnected._
- **Should `AirField` be split into smaller, more focused modules?**
  _Cohesion score 0.1126984126984127 - nodes in this community are weakly interconnected._
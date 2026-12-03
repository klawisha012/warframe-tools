# Graph Report - warframe-tools  (2026-12-03)

## Corpus Check
- 111 files · ~223,628 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2556 nodes · 6957 edges · 92 communities (84 shown, 8 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 207 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `4b2fcaf5`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- MovementProfile
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- physx.rs
- types.ts
- CapabilityModel
- plan_mpc
- reader.rs
- geometry_audit.rs
- KeySequencer
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- capability_reader.rs
- arbiter_scurve.rs
- Rust overlay
- engine.rs
- capability_model_tests.rs
- tas_combat.rs
- replay_3d.rs
- replay.rs
- execute_run
- warframe-tas/src/main.rs
- HeightMapGrid
- AsyncReplayWriter
- escape.rs
- tas_abilities_tests.rs
- replay_inspector.rs
- mpc.rs
- ReplayWriter
- ReplayApp
- LoadoutPolicyDto
- vitals.rs
- devDependencies
- live.rs
- TasAction
- abilities.rs
- replay_cmd.rs
- Geometry
- compilerOptions
- SCurveCameraArbiter
- TasPlanner
- RouteSnapshot
- Self
- TasWorldRef
- dev_api.rs
- .step
- DynamicObstacle
- movement_diagnosis.rs
- root_cause.rs
- landscape/mod.rs
- minigames_tests.rs
- FakeMem
- ReplaySession
- ReplayStore
- AStarNode
- load_wfs3
- tauri.conf.json
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)
- PxPerRadCalibrator
- permissions
- LocomotionStateDto
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- eelog.rs
- triage-labels.md
- Process
- Domain Docs
- PhysicsModel
- RgbaFrame
- capture_client_roi
- director/mod.rs
- minigames.rs
- ui_vision.rs
- test_sig_scanner.py
- ExportTests
- cs2_export.py
- entity_dump.py
- ProcessDiscoveryTests

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 93 edges
2. `plan_mpc()` - 45 edges
3. `DecisionFrame` - 43 edges
4. `TasPlanner` - 39 edges
5. `TasAction` - 38 edges
6. `TasWorldRef` - 35 edges
7. `SensedEntity` - 34 edges
8. `DynamicObstacle` - 32 edges
9. `draw_3d_viewport()` - 30 edges
10. `MovementProfile` - 30 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `rotate_hex_mask_cw()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `solve_corpus_board()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `load_wfs3()` --calls--> `replays_root()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_offline_bench.rs → crates/wf_replay/src/replay.rs
- `load_wfs3()` --calls--> `world_file_name()`  [INFERRED]
  apps/warframe-tas/tests/wfs3_offline_bench.rs → crates/wf_replay/src/replay.rs

## Import Cycles
- None detected.

## Communities (92 total, 8 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (39): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+31 more)

### Community 1 - "MovementProfile"
Cohesion: 0.11
Nodes (18): chasm_penalty(), interact_penalty(), terminal_buff_credit(), allows_operator_profile(), approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked(), detect_medium(), generate_for_medium(), LocomotionMedium (+10 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.12
Nodes (39): execute_raycast(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse, DynamicObstacleDto (+31 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "physx.rs"
Cohesion: 0.06
Nodes (69): Item, blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String (+61 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (45): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchState(), normalizeStateResponse(), POLL_INTERVAL_MS, postCtrl(), postTune(), App() (+37 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.13
Nodes (12): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+4 more)

### Community 8 - "plan_mpc"
Cohesion: 0.14
Nodes (21): plan_mpc(), plan_mpc_detects_sloped_ramp_door_and_filters_closed_door_at_depth_1(), plan_mpc_filters_air_rolls_before_closed_door_leaf_within_3m(), plan_mpc_removes_wedged_in_contact_escape_fallback(), plan_mpc_selects_sprint_before_closed_door_leaf_within_3m(), plan_mpc_strictly_prefers_collision_free_branch_over_faster_wall_hit(), air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs() (+13 more)

### Community 9 - "reader.rs"
Cohesion: 0.06
Nodes (87): obj(), is_selected(), label(), Name, Object, project(), Rarity, Arc (+79 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.10
Nodes (42): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option, Result (+34 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.19
Nodes (9): HudWaypointConfig, HudWaypointStabilizer, is_reversed(), portal_passthrough_caches_projection_across_approach(), PortalPassthrough, Default, Option, Self (+1 more)

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (33): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+25 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "capability_reader.rs"
Cohesion: 0.07
Nodes (52): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+44 more)

### Community 18 - "arbiter_scurve.rs"
Cohesion: 0.14
Nodes (13): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Option, Self (+5 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (73): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg() (+65 more)

### Community 21 - "capability_model_tests.rs"
Cohesion: 0.12
Nodes (8): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.08
Nodes (84): add3(), append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_inspected_highlight() (+76 more)

### Community 24 - "replay.rs"
Cohesion: 0.13
Nodes (29): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), BatchReport, current_git_rev(), d3_pos() (+21 more)

### Community 25 - "execute_run"
Cohesion: 0.20
Nodes (9): apply_ctrl(), build_trace_events(), build_trace_report(), execute_run(), http_trace_summary_samples_and_start_keep_work(), Vec, sample(), TraceEvent (+1 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.21
Nodes (10): cli_arg_value(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result, Self (+2 more)

### Community 27 - "HeightMapGrid"
Cohesion: 0.17
Nodes (6): HeightMapGrid, terrain_sky_router_routes_3_2km_across_140m_ridge_and_avoids_cliffs_and_deep_lake(), TerrainSkyRouter, d3(), dxz(), heuristic()

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (46): AtomicU32, Box, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+38 more)

### Community 29 - "escape.rs"
Cohesion: 0.05
Nodes (40): dot3(), dynamic_edge_penalty(), LandscapeGuidance, NavigationCorridor, normalize3(), RespawnPit, Option, Self (+32 more)

### Community 30 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 31 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 32 - "mpc.rs"
Cohesion: 0.13
Nodes (15): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, closed_door_ahead(), filter_closed_door_cands(), is_near_combat(), mode_family() (+7 more)

### Community 33 - "ReplayWriter"
Cohesion: 0.20
Nodes (12): BufWriter, append_only_writer_recovers_after_crash_truncation(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), load_rejects_legacy_single_wfscene_file_and_supports_seek_and_events_in_wfs3_run(), read_frames_stream_recovers_legacy_stuck_route_versions(), ReplayWriter, Instant (+4 more)

### Community 34 - "ReplayApp"
Cohesion: 0.13
Nodes (19): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+11 more)

### Community 35 - "LoadoutPolicyDto"
Cohesion: 0.29
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (80): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+72 more)

### Community 40 - "TasAction"
Cohesion: 0.15
Nodes (14): commitment_duration_s(), generate(), Vec, generate(), Vec, PlanContext, Option, generate() (+6 more)

### Community 41 - "abilities.rs"
Cohesion: 0.08
Nodes (13): AbilityBuildParams, DesyncCorrection, DesyncObserver, find_wormhole_target(), AirField, Default, Option, Self (+5 more)

### Community 42 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (21): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+13 more)

### Community 43 - "Geometry"
Cohesion: 0.18
Nodes (11): should_use_sky_field(), build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall(), CaveTransitionDetector, find_forward_cave_portal(), LandscapeZone, nominal_surface_y() (+3 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "SCurveCameraArbiter"
Cohesion: 0.16
Nodes (6): CursorModeStepOutput, Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, CursorMode

### Community 46 - "TasPlanner"
Cohesion: 0.09
Nodes (29): air_field_does_not_thrash_near_local_goal(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), CommitmentState, ControlDirective, CorridorRebuildReason, dist_to_polyline(), distant_moving_target_does_not_thrash_air_field_or_commitment(), dynamics_signature() (+21 more)

### Community 47 - "RouteSnapshot"
Cohesion: 0.28
Nodes (17): analyze_replay_dir(), analyze_replay_dir_with_geometry(), dir_size_bytes(), extract_events(), load_frames_only(), load_incidents(), load_incidents_and_merge_timeline_preserve_chronological_order(), LoadedReplay (+9 more)

### Community 48 - "Self"
Cohesion: 0.23
Nodes (9): build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), LandscapeConfig, LandscapeGeometryBuilder, Default, Self, Vec, SyntheticLandscape (+1 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.19
Nodes (12): clear_los_range_m(), step_archwing_6dof(), step_mpc_branch(), norm2(), norm3(), Default, Option, Self (+4 more)

### Community 50 - "dev_api.rs"
Cohesion: 0.09
Nodes (52): apply_tune_patch(), audit_route_3d(), build_objects(), build_route(), build_state(), build_trace_summary(), build_tune_map(), build_world() (+44 more)

### Community 51 - ".step"
Cohesion: 0.12
Nodes (21): pose_basis_from_matrix(), ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix() (+13 more)

### Community 52 - "DynamicObstacle"
Cohesion: 0.09
Nodes (40): audit_corridor_clips(), has_floor_along_walk(), lateral_wall_clearance(), Local3DConfig, NodeInfo, OpenItem, plan_local_3d(), point_in_aabb() (+32 more)

### Community 53 - "movement_diagnosis.rs"
Cohesion: 0.09
Nodes (34): matrix_from_yaw_pitch(), build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger() (+26 more)

### Community 54 - "root_cause.rs"
Cohesion: 0.22
Nodes (10): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+2 more)

### Community 55 - "landscape/mod.rs"
Cohesion: 0.23
Nodes (9): detect_world_topology(), GroundTrack, has_terrain_heightfield(), inv_scale_point(), LandscapeLocomotion, lookahead_along_polyline(), MacroLandscapeRoute, shape_bounds_valid() (+1 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.26
Nodes (11): default_corpus_hex_centers(), rotate_hex_mask_cw(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore(), randomized_50_corpus_7hex_boards_solve_under_5ms_total_with_ccw_shortcut(), randomized_50_grineer_wheels_solve_100_percent_with_zero_untoggles(), Rng (+3 more)

### Community 58 - "ReplaySession"
Cohesion: 0.27
Nodes (3): FinishContext, ReplaySession, Option

### Community 59 - "ReplayStore"
Cohesion: 0.23
Nodes (6): replays_root(), ReplayStore, FnOnce, Into, PathBuf, Self

### Community 60 - "AStarNode"
Cohesion: 0.28
Nodes (6): AStarNode, Eq, Ord, Ordering, PartialEq, PartialOrd

### Community 61 - "load_wfs3"
Cohesion: 0.43
Nodes (7): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), load_wfs3(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf, simulate_segment()

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.29
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 64 - "3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)"
Cohesion: 0.04
Nodes (48): 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`), 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`), 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`), 3D Spatial Sector (`sec_X_Z`) — `[Используется]`, 4. Бой, директор миссий и компьютерное зрение (`wf_autopilot`, `warframe-tas`), 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`), 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`), ArcSlot (`runtime/arc_slot.rs`) — `[Используется]` (+40 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "LocomotionStateDto"
Cohesion: 0.50
Nodes (4): LocomotionStateDto, FrameKind, LocomotionPolicy, VehicleKind

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 78 - "eelog.rs"
Cohesion: 0.08
Nodes (31): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+23 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 92 - "RgbaFrame"
Cohesion: 0.26
Nodes (14): analyze_modal_frame(), detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), extract_corpus_hex_masks(), extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), extract_narmer_observation(), paint_disc_vh(), paint_segment_vh() (+6 more)

### Community 94 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.08
Nodes (50): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+42 more)

### Community 99 - "minigames.rs"
Cohesion: 0.12
Nodes (29): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin (+21 more)

### Community 105 - "ui_vision.rs"
Cohesion: 0.14
Nodes (21): BitmapInfoHeader, CorpusHexExtraction, edit_distance(), EndlessVoteButtons, find_ui_label(), find_warframe_window(), gdi_capture_count(), modal_roi() (+13 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

## Knowledge Gaps
- **145 isolated node(s):** `MouseIn`, `KeyIn`, `MouseData`, `KeyData`, `WinRect` (+140 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **8 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `mpc.rs`, `level_render.rs`, `physx.rs`, `geometry_audit.rs`, `HudWaypointStabilizer`, `Self`, `TasWorldRef`, `dev_api.rs`, `load_wfs3`, `DynamicObstacle`, `capability_model_tests.rs`, `tas_combat.rs`, `replay_3d.rs`, `movement_diagnosis.rs`, `landscape/mod.rs`, `HeightMapGrid`, `escape.rs`, `tas_abilities_tests.rs`?**
  _High betweenness centrality (0.097) - this node is a cross-community bridge._
- **Why does `TasPlanner` connect `TasPlanner` to `mpc.rs`, `director/mod.rs`, `MovementProfile`, `CapabilityModel`, `TasAction`, `Geometry`, `HudWaypointStabilizer`, `TasWorldRef`, `engine.rs`, `DynamicObstacle`, `movement_diagnosis.rs`, `HeightMapGrid`, `escape.rs`?**
  _High betweenness centrality (0.051) - this node is a cross-community bridge._
- **Why does `WorldTopology` connect `engine.rs` to `director/mod.rs`, `CapabilityModel`, `Geometry`, `TasPlanner`, `TasWorldRef`, `capability_reader.rs`, `landscape/mod.rs`, `escape.rs`?**
  _High betweenness centrality (0.050) - this node is a cross-community bridge._
- **Are the 25 inferred relationships involving `plan_mpc()` (e.g. with `.plan_step_dt_inner()` and `clear_los_range_m()`) actually correct?**
  _`plan_mpc()` has 25 INFERRED edges - model-reasoned connections that need verification._
- **What connects `MouseIn`, `KeyIn`, `MouseData` to the rest of the system?**
  _145 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13352685050798258 - nodes in this community are weakly interconnected._
- **Should `MovementProfile` be split into smaller, more focused modules?**
  _Cohesion score 0.1053763440860215 - nodes in this community are weakly interconnected._
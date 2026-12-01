# Graph Report - warframe-tools  (2026-12-01)

## Corpus Check
- 122 files · ~263,257 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2880 nodes · 8111 edges · 131 communities (111 shown, 20 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 133 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `a6fbc155`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- String
- dev_api.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- level_render.rs
- navmesh.rs
- Geometry
- .step
- KeySequencer
- engine.rs
- reader.rs
- cache.rs
- presets.rs
- air_field.rs
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- dev_proto.rs
- Rust overlay
- CapabilityModel
- .build_with_surfaces
- Nav
- replay_3d.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- TilePlacement
- HpaGraph
- Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)
- escape.rs
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- replay.rs
- replay_inspector.rs
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- .step
- abilities.rs
- loops.rs
- vitals.rs
- FastPose
- wf-dev/src/main.rs
- tas_core_tests.rs
- TabooMemory
- TasPlanner
- 5. Детальная архитектура системы («Как строим»)
- ARCHITECTURE.md
- tas_combat.rs
- off_mesh.rs
- tas_arbiter_combat_tests.rs
- AsyncReplayWriter
- TasWorldRef
- Path
- WorldTopology
- AgentState
- plan_local_3d
- ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта
- indoor/mod.rs
- minigames_tests.rs
- FakeMem
- arbiter_scurve.rs
- ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- route.rs
- ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver
- plan_mpc
- .default
- 0015-unified-wf-dev-api-and-replay-diagnostics.md
- ArcSlot<T>
- map_render.rs
- NavSnap
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- replay_2d.rs
- hud_waypoint_probe.py
- sig_scanner.py
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- .evaluate
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- HudWaypointStabilizer
- eelog.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- MovementProfile
- Process
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- ReplaySession
- Domain Docs
- Single TAS-Only Core, Per-Medium Planners, and 20 Hz Maneuver Commitment
- capability_reader.rs
- PhysicsModel
- AsyncTileCache
- Angular Spring-Damper Camera Arbiter
- ui_vision.rs
- Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)
- capture_client_roi
- 5. Дизайн по этапам
- HeapItem
- director/mod.rs
- minigames.rs
- TasAction
- SCurveCameraArbiter
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- ReplayApp
- RuntimeCoordinator
- landscape/mod.rs
- test_sig_scanner.py
- AirField
- scurve_arbiter_tests.rs
- ExportTests
- cs2_export.py
- LoadoutPolicyDto
- world_shims.rs
- entity_dump.py
- capability_model_tests.rs
- extract_grineer_observation
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- ProcessDiscoveryTests
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- OpenItem
- taboo.rs
- warframe-tas/src/main.rs
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- Win32InputBackend
- Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan
- LevelGeometry
- Map2DState
- Ballistically Validated Takeoff Points Replacing Traversal Portals
- Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 119 edges
2. `Nav` - 105 edges
3. `HpaGraph` - 43 edges
4. `TasPlanner` - 40 edges
5. `plan_mpc()` - 37 edges
6. `TasAction` - 37 edges
7. `TilePlacement` - 37 edges
8. `room()` - 37 edges
9. `DynamicObstacle` - 36 edges
10. `DecisionFrame` - 35 edges

## Surprising Connections (you probably didn't know these)
- `execute_reload()` --references--> `ReloadRequest`  [EXTRACTED]
  apps/warframe-tas/src/tas/dev_api.rs → crates/wf_proto/src/dev_proto.rs
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `evaluate_live_mission()` --calls--> `is_selected()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_mem/src/lib.rs
- `draw_2d_navmesh()` --calls--> `nearest_point_on_route()`  [INFERRED]
  apps/wf-replay/src/replay_2d.rs → crates/wf_replay/src/replay.rs
- `append_ballistic_links()` --calls--> `sample_ballistic_arc()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_spatial/src/off_mesh.rs

## Import Cycles
- None detected.

## Communities (131 total, 20 thin omitted)

### Community 0 - "String"
Cohesion: 0.13
Nodes (26): BufWriter, analyze_frames_detects_stall_hotspot_excluding_kneel(), append_only_writer_recovers_after_crash_truncation(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_obstacles_fingerprint(), loads_legacy_wfscene_and_supports_2d_click_to_seek_and_events(), loads_wfs2_replay_with_legacy_wfn1_portals_and_wfn2_ballistic_links() (+18 more)

### Community 1 - "dev_api.rs"
Cohesion: 0.11
Nodes (47): RwLock, start(), apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_tiles_stats() (+39 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "level_render.rs"
Cohesion: 0.15
Nodes (34): analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point(), floor_band_and_picking_and_project_clip_segment_work_accurately(), HeightCell (+26 more)

### Community 4 - "navmesh.rs"
Cohesion: 0.17
Nodes (39): all_five_maneuver_chains_selected_fastest_first_and_exposed_on_nav_path_snap_and_offmesh(), astar_matches_dijkstra_cost_and_falls_back_on_teleports(), balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), components_stay_apart_without_a_link(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), disconnected_vertical_shaft_remains_reachable_and_nav_build_is_fast() (+31 more)

### Community 5 - "Geometry"
Cohesion: 0.06
Nodes (68): Item, xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box() (+60 more)

### Community 6 - ".step"
Cohesion: 0.23
Nodes (6): FocusGuard, FocusStatus, InputBackend, RecordingInputBackend, Mutex, Send

### Community 8 - "engine.rs"
Cohesion: 0.07
Nodes (56): build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg(), directive_slot() (+48 more)

### Community 9 - "reader.rs"
Cohesion: 0.06
Nodes (91): obj(), is_selected(), label(), Name, Object, project(), Rarity, Arc (+83 more)

### Community 10 - "cache.rs"
Cohesion: 0.08
Nodes (65): active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance(), build_world_surfaces(), cache_root(), CacheRuntimeStats (+57 more)

### Community 11 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 12 - "air_field.rs"
Cohesion: 0.33
Nodes (15): bridge_point_reachable(), dynamic_edge_penalty(), find_nearby_drop_opening(), has_portal_los(), is_passable_void_mechanism(), locate_tas_floor(), MacroTarget, resolve_goal_on_component() (+7 more)

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (31): classify_waypoint_kind(), contains_ci(), dist_sq(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem, hier() (+23 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "Corridor-First Routing Core — Design Spec"
Cohesion: 0.11
Nodes (18): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Constraints, 4. Approaches Considered, 5.1 Graph Layer (`nav.rs`), 5.2 Single-Truth Path Optimizer (`nav.rs` — Replaces 5 Competing Passes), 5.3 Route Lifecycle & Shared Ban Channel (`router.rs`, `cache.rs`), 5.4 Zero-Backtrack Execution (`walk_core.rs` + `walk.rs`) (+10 more)

### Community 18 - "dev_proto.rs"
Cohesion: 0.10
Nodes (51): run_elapsed(), BallisticProfileDto, CacheStatsDto, CameraArbiterDto, ClearanceTileStatusDto, CtrlRequest, default_layer(), DumpRequest (+43 more)

### Community 20 - "CapabilityModel"
Cohesion: 0.14
Nodes (10): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, Default, Option, Self (+2 more)

### Community 21 - ".build_with_surfaces"
Cohesion: 0.33
Nodes (5): LinkBox, LinkKind, overhang_balcony_launches_from_open_sky_takeoff_or_routes_via_stairs(), RawMesh, Arc

### Community 22 - "Nav"
Cohesion: 0.10
Nodes (12): cell(), d3(), in_exempt_passage(), inside(), Nav, HashMap, HashSet, Option (+4 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.08
Nodes (85): add3(), append_aabb(), append_arc_probes(), append_arc_probes_clipped(), append_ballistic_links(), append_capsule_wireframe(), append_cross(), append_deviation_geometry() (+77 more)

### Community 25 - "TilePlacement"
Cohesion: 0.24
Nodes (9): RespawnPit, Instant, Self, dynamics_signature(), mul_row_mat4(), String, TilePlacement, DynamicObstacle (+1 more)

### Community 26 - "HpaGraph"
Cohesion: 0.12
Nodes (22): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaClusterPath, HpaGraph (+14 more)

### Community 27 - "Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)"
Cohesion: 0.20
Nodes (10): 1. Замысел и цель рефакторинга (Intent & Why), 2. Цели, не-цели и анти-цели (Goals, Non-Goals, Anti-Goals), 3. Жёсткие ограничения (Constraints), 4. Рассмотренные подходы и выбор (Approaches), 6. Что остаётся на усмотрение разработчика при реализации (Left to the Builder), 7. Порядок безопасного рефакторинга (Phased Execution Roadmap), Анти-цели (Anti-Goals — что считается провалом даже при «рабочем» коде), Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`) (+2 more)

### Community 28 - "escape.rs"
Cohesion: 0.19
Nodes (18): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), EscapeManeuverKind, EscapeSolution, EscapeSolver, measure_trajectory_clearance(), narrow_open_top_pit_escapes_via_steep_bullet_jump(), norm3_or_fwd(), operator_profile_evaluates_void_sling_42_and_rejects_it_under_overhang() (+10 more)

### Community 30 - "replay.rs"
Cohesion: 0.16
Nodes (29): aggregate_batch(), analyze_frames(), analyze_replay_dir(), BatchReport, current_git_rev(), d3_pos(), DecisionFrame, dyn_obs_fingerprint() (+21 more)

### Community 31 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 33 - ".step"
Cohesion: 0.14
Nodes (20): CursorModeStepOutput, pose_basis_from_matrix(), ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir() (+12 more)

### Community 34 - "abilities.rs"
Cohesion: 0.10
Nodes (6): DesyncCorrection, DesyncObserver, Option, step_kdrive_turn(), wrap_pi(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount()

### Community 35 - "loops.rs"
Cohesion: 0.13
Nodes (19): brain_runner_20hz_stays_within_55ms_budget_under_250ms_world_rebuild_and_multimb_replay_flush(), ensure_high_res_timer(), focus_guard_releases_all_held_keys_and_buttons_within_one_tick(), KeyData, MouseData, pace_until(), percentile_99(), AtomicBool (+11 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "FastPose"
Cohesion: 0.47
Nodes (6): eye_fill_interpolator_wraps_shortest_yaw_and_fills_inter_frame_ticks(), EyeFillInterpolator, poses_distinct(), Option, wrap_pi(), FastPose

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.13
Nodes (49): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), build_tune_set_patch(), check(), director_cli_flags_build_tune_set_patch_and_validate_bounds(), DirectorCliFlags (+41 more)

### Community 40 - "tas_core_tests.rs"
Cohesion: 0.17
Nodes (15): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_escapes_corner_starting_contact_without_aimglide_freeze() (+7 more)

### Community 41 - "TabooMemory"
Cohesion: 0.13
Nodes (15): taboo_signature(), dot3(), norm3_or_z(), Iterator, Option, Self, Vec, same_portal_edge() (+7 more)

### Community 42 - "TasPlanner"
Cohesion: 0.18
Nodes (15): air_field_does_not_thrash_near_local_goal(), commitment_holds_action_across_20hz_ticks_and_interrupts_on_medium_change(), CommitmentState, distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), heavy_landing_staggers_sprint_but_landing_cancel_preserves_momentum(), movement_feature_toggles_disable_operator_and_frame_abilities(), Option (+7 more)

### Community 43 - "5. Детальная архитектура системы («Как строим»)"
Cohesion: 0.20
Nodes (10): 5.1. Чистая структура монорепозитория и граф крейтов (`5 crates + 3 apps + tools/dumper`), 5.2. Четыре неблокирующих контура времени выполнения (Zero-Freeze Runtime), 5.3. Universal Mission Director, UI-модалки, Хабы и Взлом консолей, 5.4. Двухмасштабная навигация (`Indoor` vs `Open-World Landscape`) и `TabooMemory`, 5.5. Авто-модель способностей варфреймов и транспорта (`CapabilityModel`), 5.6. S-Curve Camera & Input Arbiter (`250 Гц`, `cam_accel <= 75 rad/s²`), 5. Детальная архитектура системы («Как строим»), Капсульный `EscapeSolver` + `3D TabooMemory` (гарантия 0 затупов) (+2 more)

### Community 44 - "ARCHITECTURE.md"
Cohesion: 0.22
Nodes (4): Considered Options, Hybrid World Model (Navigation Mesh + Two-Layer PhysX), Considered Options, Self-Contained Run Replays and Native `wf-replay` Viewer

### Community 45 - "tas_combat.rs"
Cohesion: 0.18
Nodes (19): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+11 more)

### Community 46 - "off_mesh.rs"
Cohesion: 0.15
Nodes (15): lateral_yaw_redirect_curves_around_pillar_blocking_straight_arc(), BallisticPlan, dxz(), OffMeshKind, OffMeshLink, ParkourManeuver, Option, Self (+7 more)

### Community 47 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.27
Nodes (10): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation(), revive_and_capture_interact_gates() (+2 more)

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.07
Nodes (32): AtomicU32, Box, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+24 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.20
Nodes (12): clear_los_range_m(), step_archwing_6dof(), step_mpc_branch(), norm2(), norm3(), Default, Option, Self (+4 more)

### Community 50 - "Path"
Cohesion: 0.14
Nodes (18): TraceSample, TraceSamplesResponse, dir_size_bytes(), binary_wfs2_scene_dump_roundtrips_visual_and_dynamic_primitives(), Fn, Option, Result, Self (+10 more)

### Community 51 - "WorldTopology"
Cohesion: 0.12
Nodes (16): WorldTopology, CombatMovementHint, dxz(), invert_affine_mat4(), nearest_forward_geom(), plan_three_tier(), Arc, Option (+8 more)

### Community 52 - "AgentState"
Cohesion: 0.21
Nodes (6): should_cancel_gauss_rush(), gauss_needs_pre_turn_cancel(), AgentState, Default, Self, SpeedCalibrator

### Community 53 - "plan_local_3d"
Cohesion: 0.17
Nodes (23): has_floor_along_walk(), heuristic(), Local3DConfig, Local3DPath, NodeInfo, plan_local_3d(), reconstruct(), Default (+15 more)

### Community 54 - "ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта"
Cohesion: 0.33
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта

### Community 55 - "indoor/mod.rs"
Cohesion: 0.17
Nodes (14): build_taboo_adjusted_hpa(), CorridorPortal, CorridorRebuildReason, MacroCorridor, MacroCorridorLock, make_tile(), monotonic_lock_advances_without_rebuilding_on_airfield_slides_or_minor_offsets(), portal_radius() (+6 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 58 - "arbiter_scurve.rs"
Cohesion: 0.14
Nodes (12): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Option, Self (+4 more)

### Community 59 - "ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter"
Cohesion: 0.33
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter

### Community 60 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.33
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей (`To-Be` + Deletion Ledger), 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 61 - "route.rs"
Cohesion: 0.24
Nodes (11): collinear_points_are_visited_in_distance_order(), length(), path_len(), plan(), pts(), radar_basis(), radar_follows_camera_yaw(), Option (+3 more)

### Community 62 - "ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver"
Cohesion: 0.40
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver

### Community 63 - "plan_mpc"
Cohesion: 0.12
Nodes (24): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, chasm_penalty(), is_near_combat(), mode_family(), plan_mpc() (+16 more)

### Community 64 - ".default"
Cohesion: 0.28
Nodes (3): PxPerRadCalibrator, Default, Self

### Community 66 - "ArcSlot<T>"
Cohesion: 0.31
Nodes (6): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot<T>, Arc, Default, Self, T

### Community 67 - "map_render.rs"
Cohesion: 0.38
Nodes (11): draw_box(), draw_disc(), draw_line(), MapRenderInput, put_px(), render_topdown_png(), Option, Result (+3 more)

### Community 68 - "NavSnap"
Cohesion: 0.16
Nodes (6): label_components(), NavSnap, Self, Vec, Tri, wfn2_roundtrip_preserves_ballistic_links_and_reads_legacy_wfn1()

### Community 70 - "replay_2d.rs"
Cohesion: 0.15
Nodes (32): apply_click_to_seek(), build_2d_taboo_primitives(), clearance_color(), click_to_seek_synchronizes_session(), compute_world_key(), deviation_color(), draw_2d_navmesh(), draw_2d_overlays() (+24 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - ".evaluate"
Cohesion: 0.26
Nodes (5): dot3(), normalize3(), sky_ray_field_enforces_terrain_clearance_floor_over_rising_hill(), sky_ray_field_steers_cleanly_around_cliff_pillar_under_2ms(), SkyRayField

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - "HudWaypointStabilizer"
Cohesion: 0.23
Nodes (7): HudWaypointConfig, HudWaypointStabilizer, is_reversed(), Default, Option, Self, StabilizedWaypoint

### Community 78 - "eelog.rs"
Cohesion: 0.14
Nodes (17): EeLogEvent, EeLogParser, EeLogState, finish_since(), latest_state(), MissionOutcome, parse_u32_after_ci(), parser_emits_control_ready_endless_rotations_and_bounty_stages() (+9 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.25
Nodes (7): Combat & Loadout, Mission timing, Replay & Diagnostics, Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 81 - "MovementProfile"
Cohesion: 0.17
Nodes (13): AbilityBuildParams, Default, Self, interact_penalty(), terminal_buff_credit(), allows_operator_profile(), detect_medium(), generate_for_medium() (+5 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 88 - "capability_reader.rs"
Cohesion: 0.10
Nodes (43): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+35 more)

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 90 - "AsyncTileCache"
Cohesion: 0.12
Nodes (21): async_tile_cache_roundtrips_wfg2_wfn2_wfc1_without_blocking_caller(), AsyncTileCache, cache_worker_loop(), CachedTileEntry, Arc, AtomicU64, Drop, HashMap (+13 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.16
Nodes (25): analyze_modal_frame(), BitmapInfoHeader, CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_narmer_observation() (+17 more)

### Community 93 - "Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)"
Cohesion: 0.09
Nodes (21): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Real-World Constraints, 4. Approaches Considered, 5.1 Workspace, Shared Prefactor & Release Packaging, 5.2 Layer 1 — Two-Level 3D Cost-to-Go & Exact PhysX Collision, 5.3 Layer 2 — Unified Multi-Mode Physics, EMA Calibrator & Hybrid Kinodynamic MPC, 5.4 Layer 3 (Milestone 2) — Persistent Per-`tile_hash` Kinodynamic Shortcut Cache (+13 more)

### Community 94 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "HeapItem"
Cohesion: 0.28
Nodes (6): HeapItem, Eq, Ord, Ordering, PartialEq, PartialOrd

### Community 97 - "director/mod.rs"
Cohesion: 0.07
Nodes (53): PlannerDirective, bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom() (+45 more)

### Community 99 - "minigames.rs"
Cohesion: 0.14
Nodes (21): corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerStep, HackController, HackOutput, HexCandidate, is_corpus_single_component() (+13 more)

### Community 100 - "TasAction"
Cohesion: 0.15
Nodes (14): find_wormhole_target(), commitment_duration_s(), generate(), Vec, generate(), Vec, PlanContext, Option (+6 more)

### Community 102 - "SCurveCameraArbiter"
Cohesion: 0.18
Nodes (4): Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 105 - "ReplayApp"
Cohesion: 0.12
Nodes (23): App, apply_theme(), inspected_key(), main(), propagate_inspected_change(), propagate_inspected_change_syncs_bidirectionally_and_clears(), ReplayApp, Context (+15 more)

### Community 106 - "RuntimeCoordinator"
Cohesion: 0.14
Nodes (15): ArcSlot, AtomicU64, RwLock, BrainStepOutput, ControlDirective, LoopTimingStats, RecordedInputState, Arc (+7 more)

### Community 107 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (33): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), detect_world_topology_with_tiles(), find_forward_cave_portal(), GroundTrack (+25 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 110 - "scurve_arbiter_tests.rs"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "LoadoutPolicyDto"
Cohesion: 0.33
Nodes (4): LoadoutPolicyDto, Default, Self, TuneParams

### Community 114 - "world_shims.rs"
Cohesion: 0.20
Nodes (13): blocks_view(), compute_for_test(), DummyRoute, foreground_pid(), game_focused(), key_name(), pressed_key(), HashSet (+5 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "capability_model_tests.rs"
Cohesion: 0.21
Nodes (6): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec

### Community 117 - "extract_grineer_observation"
Cohesion: 0.53
Nodes (6): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), GrineerObservation, GrineerPin, solve_grineer_step()

### Community 118 - "Unified Feature-Edge Level Geometry Rendering and Visual Static Layer"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

### Community 120 - "Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)"
Cohesion: 0.20
Nodes (9): 1. Единые слои без дублирования, 2. Наглядный `Маршрут vs След` и отклонение, 3. Русский интерфейс, тёмная тема и Инспектор, Архитектура изменений, Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты), Зачем это нужно, Проверка готовности, Рассмотренные подходы (+1 more)

### Community 121 - "OpenItem"
Cohesion: 0.25
Nodes (7): OpenItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 122 - "taboo.rs"
Cohesion: 0.46
Nodes (7): LandingReject, LandingTargetKind, point_in_aabb(), Result, seg_hits_aabb(), validate_landing_zone(), validate_landing_zone_rejects_pits_and_missing_floor_unless_exempt()

### Community 123 - "warframe-tas/src/main.rs"
Cohesion: 0.38
Nodes (5): cli_arg_value(), main(), Option, String, spawn_hotkeys()

### Community 125 - "Детали изменений (`walk_core.rs` + `dev_proto.rs`)"
Cohesion: 0.20
Nodes (9): 1. Честная геометрия прямой в `straight_run()`, 2. Удержание оси маршрута (Cross-Track / Stanley-коррекция + умный `lookahead`), 3. Жёсткие и понятные ворота `Maneuver Planner`, 4. Проверка и валидация, Детали изменений (`walk_core.rs` + `dev_proto.rs`), Дизайн: Точное следование `Route` и пересмотр `Maneuver Planner` (Вариант A), Проблема (по данным реальных прогонов), Рассмотренные подходы (+1 more)

### Community 127 - "Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan

### Community 129 - "LevelGeometry"
Cohesion: 0.38
Nodes (6): FeatureEdge, LayerKind, LevelGeometry, Vec, ShadedTri, xform_point()

### Community 130 - "Map2DState"
Cohesion: 0.21
Nodes (7): ColorMode2D, level_geometry_caching_and_2d_picking(), Map2DState, Default, Self, analyze_path_clearance(), ClearanceClass

### Community 131 - "Ballistically Validated Takeoff Points Replacing Traversal Portals"
Cohesion: 0.50
Nodes (3): Ballistically Validated Takeoff Points Replacing Traversal Portals, Consequences, Considered Options

### Community 133 - "Per-Node 3D Wall Clearance Instead of Voxel Clearance Field"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

## Knowledge Gaps
- **175 isolated node(s):** `MouseData`, `KeyData`, `MouseIn`, `KeyIn`, `MouseData` (+170 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `Map2DState`, `navmesh.rs`, `reader.rs`, `cache.rs`, `air_field.rs`, `.build_with_surfaces`, `Nav`, `replay_3d.rs`, `TilePlacement`, `loops.rs`, `tas_combat.rs`, `off_mesh.rs`, `TasWorldRef`, `WorldTopology`, `plan_local_3d`, `plan_mpc`, `map_render.rs`, `NavSnap`, `replay_2d.rs`, `.evaluate`, `AsyncTileCache`, `RuntimeCoordinator`, `landscape/mod.rs`, `capability_model_tests.rs`, `taboo.rs`?**
  _High betweenness centrality (0.130) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `loops.rs`, `map_render.rs`, `HpaGraph`, `navmesh.rs`, `NavSnap`, `taboo.rs`, `RuntimeCoordinator`, `TasPlanner`, `air_field.rs`, `off_mesh.rs`, `TasWorldRef`, `world_shims.rs`, `WorldTopology`, `.build_with_surfaces`, `indoor/mod.rs`, `TilePlacement`, `AsyncTileCache`?**
  _High betweenness centrality (0.069) - this node is a cross-community bridge._
- **Why does `WorldTopology` connect `WorldTopology` to `director/mod.rs`, `engine.rs`, `RuntimeCoordinator`, `TasPlanner`, `air_field.rs`, `landscape/mod.rs`, `TasWorldRef`, `CapabilityModel`, `capability_reader.rs`?**
  _High betweenness centrality (0.038) - this node is a cross-community bridge._
- **What connects `MouseData`, `KeyData`, `MouseIn` to the rest of the system?**
  _175 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `String` be split into smaller, more focused modules?**
  _Cohesion score 0.1276595744680851 - nodes in this community are weakly interconnected._
- **Should `dev_api.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10726950354609929 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
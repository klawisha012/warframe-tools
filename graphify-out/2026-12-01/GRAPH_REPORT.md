# Graph Report - warframe-tools  (2026-12-01)

## Corpus Check
- 119 files · ~249,141 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2778 nodes · 7722 edges · 126 communities (107 shown, 19 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 141 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `f8e1a48b`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- replay_2d.rs
- MovementProfile
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- String
- TabooMemory
- Geometry
- mpc.rs
- KeySequencer
- engine.rs
- reader.rs
- cache.rs
- presets.rs
- Nav
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- dev_proto.rs
- Rust overlay
- ReplaySession
- level_render.rs
- Map2DState
- replay_3d.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`)
- HpaGraph
- Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)
- HeightMapGrid
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- plan_local_3d
- navmesh.rs
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- .step
- abilities.rs
- world_shims.rs
- vitals.rs
- escape.rs
- wf-dev/src/main.rs
- plan_mpc
- 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`)
- tas_arbiter_combat_tests.rs
- 5. Детальная архитектура системы («Как строим»)
- ARCHITECTURE.md
- tas_combat.rs
- TasPlanner
- replay_inspector.rs
- AsyncReplayWriter
- TasWorldRef
- ReplayApp
- V
- CapabilityModel
- dxz
- ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта
- Self
- minigames_tests.rs
- FakeMem
- Self
- ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- route.rs
- ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver
- indoor/mod.rs
- 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)
- 0015-unified-wf-dev-api-and-replay-diagnostics.md
- .build
- Option
- TasAction
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- OpenItem
- hud_waypoint_probe.py
- sig_scanner.py
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- physx.rs
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- HudWaypointStabilizer
- eelog.rs
- triage-labels.md
- Глоссарий понятий и алгоритмов `warframe-tools`
- WorldClearance
- Process
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- SCurveCameraArbiter
- Domain Docs
- Single TAS-Only Core, Per-Medium Planners, and 20 Hz Maneuver Commitment
- capability_reader.rs
- PhysicsModel
- NavSnap
- Angular Spring-Damper Camera Arbiter
- RgbaFrame
- Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)
- capture_client_roi
- 5. Дизайн по этапам
- landscape/mod.rs
- director/mod.rs
- minigames.rs
- Option
- replay.rs
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- ui_vision.rs
- map_render.rs
- 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`)
- test_sig_scanner.py
- 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`)
- scurve_arbiter_tests.rs
- ExportTests
- cs2_export.py
- AStarNode
- DynamicObstacle
- entity_dump.py
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- ProcessDiscoveryTests
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- taboo.rs
- RawMesh
- warframe-tas/src/main.rs
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan
- Ballistically Validated Takeoff Points Replacing Traversal Portals
- Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 104 edges
2. `Nav` - 86 edges
3. `TasPlanner` - 41 edges
4. `HpaGraph` - 39 edges
5. `plan_mpc()` - 37 edges
6. `DecisionFrame` - 37 edges
7. `TasAction` - 36 edges
8. `TasWorldRef` - 34 edges
9. `TilePlacement` - 34 edges
10. `SensedEntity` - 33 edges

## Surprising Connections (you probably didn't know these)
- `evaluate_live_mission()` --calls--> `is_selected()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_mem/src/lib.rs
- `run_elapsed()` --references--> `RunResponse`  [EXTRACTED]
  apps/wf-dev/src/main.rs → crates/wf_proto/src/dev_proto.rs
- `draw_2d_navmesh()` --calls--> `nearest_point_on_route()`  [INFERRED]
  apps/wf-replay/src/replay_2d.rs → crates/wf_replay/src/replay.rs
- `draw_3d_viewport()` --calls--> `dynamic_obstacles_fingerprint()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_replay/src/replay.rs
- `draw_3d_viewport()` --calls--> `nearest_point_on_route()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_replay/src/replay.rs

## Import Cycles
- None detected.

## Communities (126 total, 19 thin omitted)

### Community 0 - "replay_2d.rs"
Cohesion: 0.15
Nodes (30): apply_click_to_seek(), build_2d_taboo_primitives(), clearance_color(), click_to_seek_synchronizes_session(), compute_world_key(), deviation_color(), draw_2d_navmesh(), draw_2d_overlays() (+22 more)

### Community 1 - "MovementProfile"
Cohesion: 0.08
Nodes (23): profile_label(), AirField, dot3(), dynamic_edge_penalty(), LandscapeGuidance, normalize3(), Option, Self (+15 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "String"
Cohesion: 0.15
Nodes (16): BufWriter, ReplayEntry, ReplayMeta, replays_root(), ReplayStore, ReplayWriter, FnOnce, Instant (+8 more)

### Community 4 - "TabooMemory"
Cohesion: 0.20
Nodes (7): Iterator, Vec, same_portal_edge(), seg_hits_cylinder(), taboo_memory_escalates_radius_and_edge_penalty_and_expires_after_ttl(), TabooMemory, TabooVolume

### Community 5 - "Geometry"
Cohesion: 0.12
Nodes (18): capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), clearance_field_roundtrips_binary_and_points_gradient_toward_corridor_center(), DynamicShape, Geometry, geometry_from_shapes_handles_extreme_and_non_finite_bounds(), GeometrySnap, Mesh, mesh_bvh_binary_and_geometry_snap_binary_roundtrip_and_raycast_normal() (+10 more)

### Community 6 - "mpc.rs"
Cohesion: 0.13
Nodes (14): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, interact_penalty(), mode_family(), Default, Option (+6 more)

### Community 8 - "engine.rs"
Cohesion: 0.07
Nodes (54): build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg(), directive_slot() (+46 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (78): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+70 more)

### Community 10 - "cache.rs"
Cohesion: 0.08
Nodes (65): active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance(), build_world_surfaces(), cache_root(), CacheRuntimeStats (+57 more)

### Community 11 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 12 - "Nav"
Cohesion: 0.10
Nodes (12): cell(), in_exempt_passage(), inside(), Nav, point_outside_the_mesh_snaps_only_when_close(), HashMap, HashSet, Option (+4 more)

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (30): classify_waypoint_kind(), contains_ci(), dist_sq(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem, hier() (+22 more)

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
Cohesion: 0.05
Nodes (103): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_tiles_stats(), build_trace_events(), build_trace_report() (+95 more)

### Community 21 - "level_render.rs"
Cohesion: 0.18
Nodes (31): canon_edge_key(), cross(), dot(), FeatureEdge, floor_band_and_picking_and_project_clip_segment_work_accurately(), HeightCell, kind_name(), LayerKind (+23 more)

### Community 22 - "Map2DState"
Cohesion: 0.21
Nodes (8): ColorMode2D, level_geometry_caching_and_2d_picking(), Map2DState, Default, Option, Self, analyze_path_clearance(), ClearanceClass

### Community 23 - "replay_3d.rs"
Cohesion: 0.08
Nodes (86): add3(), append_aabb(), append_arc_probes(), append_arc_probes_clipped(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles() (+78 more)

### Community 25 - "1. Модель мира и геометрия (`wf_spatial`, `wf_mem`)"
Cohesion: 0.12
Nodes (16): 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`), Clearance Field (Поле клиренса, `WFC1`) — `[Частично / Legacy]`, Dynamic Obstacle (Динамическое препятствие) — `[Используется]`, HeightField (Карта высот) — `[Используется]`, Interactive Barrier (Интерактивный барьер) — `[Частично / Legacy]`, Navigation Mesh (Навмеш, `Nav`, `WFN1`/`WFN2`) — `[Частично / Legacy]`, PhysX Surface Graph (`TileSurfaceGraph`, `WFSG`) — `[Частично / Legacy]`, Respawn Pit (Яма респавна) — `[Используется]` (+8 more)

### Community 26 - "HpaGraph"
Cohesion: 0.12
Nodes (22): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaClusterPath, HpaGraph (+14 more)

### Community 27 - "Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)"
Cohesion: 0.20
Nodes (10): 1. Замысел и цель рефакторинга (Intent & Why), 2. Цели, не-цели и анти-цели (Goals, Non-Goals, Anti-Goals), 3. Жёсткие ограничения (Constraints), 4. Рассмотренные подходы и выбор (Approaches), 6. Что остаётся на усмотрение разработчика при реализации (Left to the Builder), 7. Порядок безопасного рефакторинга (Phased Execution Roadmap), Анти-цели (Anti-Goals — что считается провалом даже при «рабочем» коде), Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`) (+2 more)

### Community 30 - "plan_local_3d"
Cohesion: 0.17
Nodes (22): has_floor_along_walk(), Local3DConfig, Local3DPath, NodeInfo, plan_local_3d(), reconstruct(), Default, HashMap (+14 more)

### Community 31 - "navmesh.rs"
Cohesion: 0.16
Nodes (32): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), components_stay_apart_without_a_link(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), d3(), lift(), nearest_prefers_same_floor_and_snaps_exit_behind_wall() (+24 more)

### Community 33 - ".step"
Cohesion: 0.11
Nodes (22): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix(), CameraBasis (+14 more)

### Community 34 - "abilities.rs"
Cohesion: 0.07
Nodes (12): DesyncCorrection, DesyncObserver, Option, step_kdrive_turn(), wrap_pi(), bent_60_deg_corridor_geom(), box_tris(), floor_quad() (+4 more)

### Community 35 - "world_shims.rs"
Cohesion: 0.20
Nodes (13): blocks_view(), compute_for_test(), DummyRoute, foreground_pid(), game_focused(), key_name(), pressed_key(), HashSet (+5 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "escape.rs"
Cohesion: 0.19
Nodes (18): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), EscapeManeuverKind, EscapeSolution, EscapeSolver, measure_trajectory_clearance(), narrow_open_top_pit_escapes_via_steep_bullet_jump(), norm3_or_fwd(), operator_profile_evaluates_void_sling_42_and_rejects_it_under_overhang() (+10 more)

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.13
Nodes (51): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), build_tune_set_patch(), check(), director_cli_flags_build_tune_set_patch_and_validate_bounds(), DirectorCliFlags (+43 more)

### Community 40 - "plan_mpc"
Cohesion: 0.14
Nodes (24): plan_mpc(), box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact() (+16 more)

### Community 41 - "2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`)"
Cohesion: 0.15
Nodes (13): 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`), AirField (3D-воксельное поле стоимости, `wf_autopilot::air_field`) — `[Используется]`, Any-Angle Path (Funnel / String-Pulling) — `[Частично / Legacy]`, Corridor Integrity Guard & Corridor-First Optimizer (`Nav::optimize_path`) — `[Частично / Legacy]`, Hierarchical Pathfinding (HPA*, `HpaGraph`) — `[Частично / Legacy]`, HUD Waypoint Pipeline (`HudDoorwayWaypoint`, `wf_mem::hud_waypoint`) — `[Используется]`, Local 3D PhysX Router (`plan_local_3d`, `HudWaypointLocal3D`) — `[Используется]`, MacroCorridor & MacroCorridorLock (`wf_spatial::indoor`) — `[Частично / Legacy]` (+5 more)

### Community 42 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.27
Nodes (10): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation(), revive_and_capture_interact_gates() (+2 more)

### Community 43 - "5. Детальная архитектура системы («Как строим»)"
Cohesion: 0.20
Nodes (10): 5.1. Чистая структура монорепозитория и граф крейтов (`5 crates + 3 apps + tools/dumper`), 5.2. Четыре неблокирующих контура времени выполнения (Zero-Freeze Runtime), 5.3. Universal Mission Director, UI-модалки, Хабы и Взлом консолей, 5.4. Двухмасштабная навигация (`Indoor` vs `Open-World Landscape`) и `TabooMemory`, 5.5. Авто-модель способностей варфреймов и транспорта (`CapabilityModel`), 5.6. S-Curve Camera & Input Arbiter (`250 Гц`, `cam_accel <= 75 rad/s²`), 5. Детальная архитектура системы («Как строим»), Капсульный `EscapeSolver` + `3D TabooMemory` (гарантия 0 затупов) (+2 more)

### Community 44 - "ARCHITECTURE.md"
Cohesion: 0.22
Nodes (4): Considered Options, Hybrid World Model (Navigation Mesh + Two-Layer PhysX), Considered Options, Self-Contained Run Replays and Native `wf-replay` Viewer

### Community 45 - "tas_combat.rs"
Cohesion: 0.18
Nodes (19): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+11 more)

### Community 46 - "TasPlanner"
Cohesion: 0.11
Nodes (22): RespawnPit, air_field_does_not_thrash_near_local_goal(), CommitmentState, ControlDirective, distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), dynamics_signature(), heavy_landing_staggers_sprint_but_landing_cancel_preserves_momentum() (+14 more)

### Community 47 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.07
Nodes (32): AtomicU32, Box, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+24 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.16
Nodes (17): AbilityBuildParams, clear_los_range_m(), find_wormhole_target(), Default, Self, step_archwing_6dof(), gauss_needs_pre_turn_cancel(), step_mpc_branch() (+9 more)

### Community 50 - "ReplayApp"
Cohesion: 0.12
Nodes (23): App, apply_theme(), inspected_key(), main(), propagate_inspected_change(), propagate_inspected_change_syncs_bidirectionally_and_clears(), ReplayApp, Context (+15 more)

### Community 51 - "V"
Cohesion: 0.18
Nodes (21): xform_shape_point(), add(), Capsule, cell(), conj(), cross(), dot(), inv_dir() (+13 more)

### Community 52 - "CapabilityModel"
Cohesion: 0.14
Nodes (11): should_cancel_gauss_rush(), CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, Default, Option (+3 more)

### Community 53 - "dxz"
Cohesion: 0.12
Nodes (16): WorldTopology, CombatMovementHint, dxz(), invert_affine_mat4(), nearest_forward_geom(), Arc, Option, Send (+8 more)

### Community 54 - "ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта"
Cohesion: 0.33
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта

### Community 55 - "Self"
Cohesion: 0.20
Nodes (10): build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), LandscapeConfig, LandscapeGeometryBuilder, Default, Self, Vec, SyntheticLandscape (+2 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 58 - "Self"
Cohesion: 0.17
Nodes (7): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Self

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

### Community 63 - "indoor/mod.rs"
Cohesion: 0.17
Nodes (15): build_taboo_adjusted_hpa(), CorridorPortal, CorridorRebuildReason, MacroCorridor, MacroCorridorLock, make_tile(), monotonic_lock_advances_without_rebuilding_on_airfield_slides_or_minor_offsets(), portal_radius() (+7 more)

### Community 64 - "3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)"
Cohesion: 0.18
Nodes (11): 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`), Ballistic Arc Check (Баллистическая проверка дуги) — `[Используется]`, Camera Arbiter & S-Curve Steering (`TasArbiter`, `SCurveArbiter`) — `[Используется]`, Capability Model & Frame Abilities (`capabilities`, `abilities`) — `[Используется]`, Escape Maneuvers (`wf_autopilot::escape`) — `[Используется]`, Landing Slide (Подкат при приземлении) — `[Используется]`, Locomotion Medium & Medium Planners (`planners/{ground,air,operator,water_flight}`) — `[Используется]`, Maneuver Commitment (`CommitmentState`) — `[Используется]` (+3 more)

### Community 66 - ".build"
Cohesion: 0.22
Nodes (9): analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point(), navmesh_emits_only_boundary_contours_without_internal_diagonals(), primitives_heightfield_holes_convex_capsule_sphere_and_dynamic_emit_true_shapes(), Self, Vec, trimesh_cube_emits_12_crease_edges_and_zero_diagonals_and_open_sheet_emits_boundary() (+1 more)

### Community 67 - "Option"
Cohesion: 0.34
Nodes (13): actor_array(), actors(), np_physics(), Rd, Rd<'_, M>, read_actor(), read_shape(), Fn (+5 more)

### Community 68 - "TasAction"
Cohesion: 0.10
Nodes (18): commitment_duration_s(), chasm_penalty(), generate(), Vec, generate(), Vec, PlanContext, Option (+10 more)

### Community 70 - "OpenItem"
Cohesion: 0.25
Nodes (7): OpenItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "physx.rs"
Cohesion: 0.20
Nodes (13): classify_dynamic_box(), Geom, GeomSnap, info(), is_dynamic_obstacle(), Iso, Kind, qmul() (+5 more)

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - "HudWaypointStabilizer"
Cohesion: 0.23
Nodes (7): HudWaypointConfig, HudWaypointStabilizer, is_reversed(), Default, Option, Self, StabilizedWaypoint

### Community 78 - "eelog.rs"
Cohesion: 0.09
Nodes (29): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+21 more)

### Community 80 - "Глоссарий понятий и алгоритмов `warframe-tools`"
Cohesion: 0.33
Nodes (5): 4. Бой, директор миссий и компьютерное зрение (`wf_autopilot`, `warframe-tas`), Combat System (`tas_combat`, `WeaponSlot`, `LoadoutPolicy`) — `[Используется]`, MissionDirector (`wf_autopilot::director`) — `[Используется]`, UI Vision & OCR Launcher (`apps/warframe-tas/src/ui_vision.rs`) — `[Используется]`, Глоссарий понятий и алгоритмов `warframe-tools`

### Community 81 - "WorldClearance"
Cohesion: 0.18
Nodes (5): plan_three_tier(), ClearanceField, HashMap, StaticWatch, WorldClearance

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 85 - "SCurveCameraArbiter"
Cohesion: 0.12
Nodes (13): CursorModeStepOutput, pose_basis_from_matrix(), Default, Option, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, TransitionGate (+5 more)

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 88 - "capability_reader.rs"
Cohesion: 0.07
Nodes (60): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+52 more)

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 90 - "NavSnap"
Cohesion: 0.24
Nodes (4): NavSnap, Self, Tri, wfn2_roundtrip_reads_legacy_wfn1_and_skips_legacy_ballistic_links()

### Community 92 - "RgbaFrame"
Cohesion: 0.19
Nodes (20): analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_narmer_observation(), find_warframe_window() (+12 more)

### Community 93 - "Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)"
Cohesion: 0.09
Nodes (21): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Real-World Constraints, 4. Approaches Considered, 5.1 Workspace, Shared Prefactor & Release Packaging, 5.2 Layer 1 — Two-Level 3D Cost-to-Go & Exact PhysX Collision, 5.3 Layer 2 — Unified Multi-Mode Physics, EMA Calibrator & Hybrid Kinodynamic MPC, 5.4 Layer 3 (Milestone 2) — Persistent Per-`tile_hash` Kinodynamic Shortcut Cache (+13 more)

### Community 94 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "landscape/mod.rs"
Cohesion: 0.24
Nodes (10): detect_world_topology(), detect_world_topology_with_tiles(), GroundTrack, has_terrain_heightfield(), inv_scale_point(), LandscapeLocomotion, lookahead_along_polyline(), MacroLandscapeRoute (+2 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.08
Nodes (48): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+40 more)

### Community 99 - "minigames.rs"
Cohesion: 0.12
Nodes (27): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin (+19 more)

### Community 100 - "Option"
Cohesion: 0.38
Nodes (6): CaveTransitionDetector, find_forward_cave_portal(), LandscapeZone, nominal_surface_y(), overhead_ceiling_clearance(), Option

### Community 102 - "replay.rs"
Cohesion: 0.13
Nodes (39): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_replay_dir(), append_only_writer_recovers_after_crash_truncation(), BatchReport, current_git_rev(), d3_pos() (+31 more)

### Community 105 - "ui_vision.rs"
Cohesion: 0.22
Nodes (13): BitmapInfoHeader, edit_distance(), find_ui_label(), gdi_capture_count(), normalize_ui_token(), ocr_scan_image_path(), OcrTextBox, poll_modal_vision_is_zero_cost_when_modal_is_none() (+5 more)

### Community 106 - "map_render.rs"
Cohesion: 0.38
Nodes (11): draw_box(), draw_disc(), draw_line(), MapRenderInput, put_px(), render_topdown_png(), Option, Result (+3 more)

### Community 107 - "5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`)"
Cohesion: 0.29
Nodes (7): 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`), ArcSlot & EyeFillInterpolator (`runtime/arc_slot.rs`) — `[Используется]`, AsyncTileCache (`runtime/tile_cache.rs`) — `[Используется]`, Dev HTTP API (`tas/dev_api.rs`, `wf_proto`, `wf-dev`) — `[Используется]`, EE.log Parser (`runtime/eelog.rs`) — `[Используется]`, Focus Guard (`runtime/loops.rs`) — `[Используется]`, Memory Reader & Signature Scanner (`wf_mem::reader`, `offsets.rs`, `tools/dumper`) — `[Используется]`

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`)"
Cohesion: 0.29
Nodes (7): 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`), Attach Gap (Разрыв подключения) — `[Используется]`, Decision Frame (Кадр решения) — `[Используется]`, Gameplay Time (Игровое время) — `[Используется]`, Run Replay (`WFR1` / `WFS2`, `AsyncReplayWriter`) — `[Используется]`, Stall Hotspot (Очаг застревания) — `[Используется]`, `wf-replay` (Просмотрщик прогонов 2D/3D) — `[Используется]`

### Community 110 - "scurve_arbiter_tests.rs"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "AStarNode"
Cohesion: 0.28
Nodes (6): AStarNode, Eq, Ord, Ordering, PartialEq, PartialOrd

### Community 114 - "DynamicObstacle"
Cohesion: 0.17
Nodes (17): TraceSample, dyn_obs_fingerprint(), dynamic_obstacles_fingerprint(), binary_wfs2_scene_dump_roundtrips_visual_and_dynamic_primitives(), Fn, Option, Result, Self (+9 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 118 - "Unified Feature-Edge Level Geometry Rendering and Visual Static Layer"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

### Community 120 - "Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)"
Cohesion: 0.20
Nodes (9): 1. Единые слои без дублирования, 2. Наглядный `Маршрут vs След` и отклонение, 3. Русский интерфейс, тёмная тема и Инспектор, Архитектура изменений, Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты), Зачем это нужно, Проверка готовности, Рассмотренные подходы (+1 more)

### Community 121 - "taboo.rs"
Cohesion: 0.17
Nodes (16): dot3(), LandingReject, LandingTargetKind, norm3_or_z(), point_in_aabb(), Option, Result, Self (+8 more)

### Community 122 - "RawMesh"
Cohesion: 0.42
Nodes (5): label_components(), level_links_connect_floors_and_doors(), LinkBox, RawMesh, Arc

### Community 123 - "warframe-tas/src/main.rs"
Cohesion: 0.38
Nodes (5): cli_arg_value(), main(), Option, String, spawn_hotkeys()

### Community 125 - "Детали изменений (`walk_core.rs` + `dev_proto.rs`)"
Cohesion: 0.20
Nodes (9): 1. Честная геометрия прямой в `straight_run()`, 2. Удержание оси маршрута (Cross-Track / Stanley-коррекция + умный `lookahead`), 3. Жёсткие и понятные ворота `Maneuver Planner`, 4. Проверка и валидация, Детали изменений (`walk_core.rs` + `dev_proto.rs`), Дизайн: Точное следование `Route` и пересмотр `Maneuver Planner` (Вариант A), Проблема (по данным реальных прогонов), Рассмотренные подходы (+1 more)

### Community 127 - "Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan

### Community 131 - "Ballistically Validated Takeoff Points Replacing Traversal Portals"
Cohesion: 0.50
Nodes (3): Ballistically Validated Takeoff Points Replacing Traversal Portals, Consequences, Considered Options

### Community 133 - "Per-Node 3D Wall Clearance Instead of Voxel Clearance Field"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

## Knowledge Gaps
- **219 isolated node(s):** `MouseIn`, `KeyIn`, `MouseData`, `KeyData`, `WinRect` (+214 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **19 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `replay_2d.rs`, `MovementProfile`, `reader.rs`, `cache.rs`, `Nav`, `Map2DState`, `replay_3d.rs`, `HeightMapGrid`, `plan_local_3d`, `navmesh.rs`, `abilities.rs`, `plan_mpc`, `tas_combat.rs`, `TasPlanner`, `TasWorldRef`, `V`, `dxz`, `Self`, `Option`, `physx.rs`, `WorldClearance`, `landscape/mod.rs`, `Option`, `map_render.rs`, `taboo.rs`, `RawMesh`?**
  _High betweenness centrality (0.112) - this node is a cross-community bridge._
- **Why does `SceneDump` connect `DynamicObstacle` to `replay_2d.rs`, `String`, `Geometry`, `replay.rs`, `engine.rs`, `AsyncReplayWriter`, `ReplaySession`, `Map2DState`, `replay_3d.rs`, `NavSnap`?**
  _High betweenness centrality (0.044) - this node is a cross-community bridge._
- **Why does `Memory` connect `wf_mem/src/hud_waypoint.rs` to `reader.rs`, `Option`, `physx.rs`, `vitals.rs`?**
  _High betweenness centrality (0.039) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `MouseData` to the rest of the system?**
  _219 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `replay_2d.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.14603174603174604 - nodes in this community are weakly interconnected._
- **Should `MovementProfile` be split into smaller, more focused modules?**
  _Cohesion score 0.08326530612244898 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
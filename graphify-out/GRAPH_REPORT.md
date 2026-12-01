# Graph Report - warframe-tools  (2026-12-01)

## Corpus Check
- 116 files · ~255,523 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2785 nodes · 7854 edges · 124 communities (103 shown, 21 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 126 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `231d3f3c`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- AsyncReplayWriter
- Self
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- AirField
- navmesh.rs
- physx.rs
- presets.rs
- KeySequencer
- engine.rs
- reader.rs
- cache.rs
- TasApp
- ReplayWriter
- .locate
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- dev_proto.rs
- Rust overlay
- capability_reader.rs
- plan_mpc
- Nav
- replay_3d.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- loops.rs
- HpaGraph
- Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)
- level_render.rs
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- world_shims.rs
- replay.rs
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- .step
- abilities.rs
- TasAction
- vitals.rs
- dev_api.rs
- wf-dev/src/main.rs
- tas_core_tests.rs
- Win32InputBackend
- TasPlanner
- 5. Детальная архитектура системы («Как строим»)
- ARCHITECTURE.md
- Geometry
- off_mesh.rs
- RuntimeCoordinator
- replay_inspector.rs
- TasWorldRef
- MacroCorridorLock
- wf_spatial/src/lib.rs
- map_render.rs
- SceneDump
- ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта
- capture_client_roi
- minigames_tests.rs
- escape.rs
- arbiter_scurve.rs
- ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- route.rs
- ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver
- HeapItem
- NavSnap
- 0015-unified-wf-dev-api-and-replay-diagnostics.md
- PxPerRadCalibrator
- CapabilitySnapshot
- ArcSlot<T>
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- .step
- PhysicsModel
- sig_scanner.py
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- capability_model_tests.rs
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- Object
- eelog.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- tas_arbiter_combat_tests.rs
- Process
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- FastPose
- Domain Docs
- Single TAS-Only Core, Per-Medium Planners, and 20 Hz Maneuver Commitment
- extract_grineer_observation
- TilePlacement
- AsyncTileCache
- Angular Spring-Damper Camera Arbiter
- ui_vision.rs
- Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)
- HudMissionControls
- 5. Дизайн по этапам
- CapabilityModel
- director/mod.rs
- .evaluate
- minigames.rs
- InteractiveMarker
- tas_abilities_tests.rs
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- WalkCounters
- TabooMemory
- landscape/mod.rs
- test_sig_scanner.py
- taboo.rs
- scurve_arbiter_tests.rs
- ExportTests
- cs2_export.py
- .nearest_in_clear
- ReplaySession
- entity_dump.py
- SpeedCalibrator
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- ProcessDiscoveryTests
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan
- Ballistically Validated Takeoff Points Replacing Traversal Portals
- Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 112 edges
2. `Nav` - 104 edges
3. `HpaGraph` - 41 edges
4. `plan_mpc()` - 37 edges
5. `TasAction` - 37 edges
6. `room()` - 37 edges
7. `LevelGeometry` - 36 edges
8. `DecisionFrame` - 35 edges
9. `TilePlacement` - 34 edges
10. `SensedEntity` - 33 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `evaluate_live_mission()` --calls--> `is_selected()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_mem/src/lib.rs
- `draw_2d_navmesh()` --calls--> `nearest_point_on_route()`  [INFERRED]
  apps/wf-replay/src/replay_2d.rs → crates/wf_replay/src/replay.rs
- `append_ballistic_links()` --calls--> `sample_ballistic_arc()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_spatial/src/off_mesh.rs
- `draw_3d_viewport()` --calls--> `dynamic_obstacles_fingerprint()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_replay/src/replay.rs

## Import Cycles
- None detected.

## Communities (124 total, 21 thin omitted)

### Community 0 - "AsyncReplayWriter"
Cohesion: 0.07
Nodes (32): AtomicU32, Box, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent (+24 more)

### Community 1 - "Self"
Cohesion: 0.17
Nodes (7): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Self

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 4 - "navmesh.rs"
Cohesion: 0.19
Nodes (29): all_five_maneuver_chains_selected_fastest_first_and_exposed_on_nav_path_snap_and_offmesh(), balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), components_stay_apart_without_a_link(), disconnected_vertical_shaft_remains_reachable_and_nav_build_is_fast(), free_drop_links_a_ledge_to_the_floor_below(), lift(), optimize_path_centers_wall_hugging_corner_invariantly() (+21 more)

### Community 5 - "physx.rs"
Cohesion: 0.06
Nodes (68): blocks_movement(), is_visual_static(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box() (+60 more)

### Community 6 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 8 - "engine.rs"
Cohesion: 0.06
Nodes (61): build_replay_records(), build_scene_dump(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg(), directive_slot(), evaluate_live_mission() (+53 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (76): all_types(), AvatarTracker, build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static(), capture_with() (+68 more)

### Community 10 - "cache.rs"
Cohesion: 0.08
Nodes (65): active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance(), build_world_surfaces(), cache_root(), CacheRuntimeStats (+57 more)

### Community 11 - "TasApp"
Cohesion: 0.09
Nodes (32): Cmd, collect_hud_screen_segments(), configure_overlay_window(), hotkey(), hud_layer_style(), HudLevelCache, HudSegment, LuaObj (+24 more)

### Community 12 - "ReplayWriter"
Cohesion: 0.13
Nodes (16): BufWriter, append_only_writer_recovers_after_crash_truncation(), dyn_obs_fingerprint(), now_unix_ms(), replays_root(), ReplayStore, ReplayWriter, FnOnce (+8 more)

### Community 13 - ".locate"
Cohesion: 0.26
Nodes (13): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), d3(), level_links_connect_floors_and_doors(), path_goes_around_a_wall_instead_of_through_it(), path_in_an_open_room_is_straight(), portal_aware_floor_routing_avoids_oscillation_on_same_floor_exit_and_drops_for_lower_exit() (+5 more)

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
Nodes (48): build_tiles_stats(), execute_raycast(), run_elapsed(), BallisticProfileDto, CacheStatsDto, CameraArbiterDto, ClearanceTileStatusDto, CtrlRequest (+40 more)

### Community 20 - "capability_reader.rs"
Cohesion: 0.28
Nodes (21): classifies_all_six_warframes_and_generic_fallback(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), detects_carryable_attachment_and_nullifier_bubble_proximity(), dist3(), hierarchy_matches_any() (+13 more)

### Community 21 - "plan_mpc"
Cohesion: 0.10
Nodes (30): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, chasm_penalty(), gauss_needs_pre_turn_cancel(), interact_penalty(), is_near_combat() (+22 more)

### Community 22 - "Nav"
Cohesion: 0.12
Nodes (11): cell(), in_exempt_passage(), inside(), LinkBox, Nav, Arc, HashMap, HashSet (+3 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.05
Nodes (107): apply_theme(), inspected_key(), main(), propagate_inspected_change(), propagate_inspected_change_syncs_bidirectionally_and_clears(), ReplayApp, App, Context (+99 more)

### Community 25 - "loops.rs"
Cohesion: 0.12
Nodes (20): brain_runner_20hz_stays_within_55ms_budget_under_250ms_world_rebuild_and_multimb_replay_flush(), ensure_high_res_timer(), focus_guard_releases_all_held_keys_and_buttons_within_one_tick(), KeyData, MouseData, pace_until(), percentile_99(), AtomicBool (+12 more)

### Community 26 - "HpaGraph"
Cohesion: 0.12
Nodes (22): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaGraph, HpaPortal (+14 more)

### Community 27 - "Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)"
Cohesion: 0.20
Nodes (10): 1. Замысел и цель рефакторинга (Intent & Why), 2. Цели, не-цели и анти-цели (Goals, Non-Goals, Anti-Goals), 3. Жёсткие ограничения (Constraints), 4. Рассмотренные подходы и выбор (Approaches), 6. Что остаётся на усмотрение разработчика при реализации (Left to the Builder), 7. Порядок безопасного рефакторинга (Phased Execution Roadmap), Анти-цели (Anti-Goals — что считается провалом даже при «рабочем» коде), Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`) (+2 more)

### Community 28 - "level_render.rs"
Cohesion: 0.06
Nodes (80): apply_click_to_seek(), build_2d_taboo_primitives(), clearance_color(), click_to_seek_synchronizes_session(), ColorMode2D, compute_world_key(), deviation_color(), draw_2d_navmesh() (+72 more)

### Community 30 - "world_shims.rs"
Cohesion: 0.20
Nodes (13): blocks_view(), compute_for_test(), DummyRoute, foreground_pid(), game_focused(), key_name(), pressed_key(), HashSet (+5 more)

### Community 31 - "replay.rs"
Cohesion: 0.13
Nodes (41): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_replay_dir(), BatchReport, current_git_rev(), d3_pos(), DecisionFrame (+33 more)

### Community 33 - ".step"
Cohesion: 0.13
Nodes (19): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix(), CameraBasis (+11 more)

### Community 34 - "abilities.rs"
Cohesion: 0.09
Nodes (10): AbilityBuildParams, DesyncCorrection, DesyncObserver, Default, Option, Self, should_cancel_gauss_rush(), step_kdrive_turn() (+2 more)

### Community 35 - "TasAction"
Cohesion: 0.16
Nodes (12): generate(), Vec, generate(), Vec, PlanContext, Option, generate(), Vec (+4 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "dev_api.rs"
Cohesion: 0.10
Nodes (48): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+40 more)

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.14
Nodes (47): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), build_tune_set_patch(), check(), director_cli_flags_build_tune_set_patch_and_validate_bounds(), DirectorCliFlags (+39 more)

### Community 40 - "tas_core_tests.rs"
Cohesion: 0.17
Nodes (15): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_escapes_corner_starting_contact_without_aimglide_freeze() (+7 more)

### Community 42 - "TasPlanner"
Cohesion: 0.16
Nodes (18): air_field_does_not_thrash_near_local_goal(), commitment_duration_s(), commitment_holds_action_across_20hz_ticks_and_interrupts_on_medium_change(), CommitmentState, ControlDirective, distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), dynamics_signature() (+10 more)

### Community 43 - "5. Детальная архитектура системы («Как строим»)"
Cohesion: 0.20
Nodes (10): 5.1. Чистая структура монорепозитория и граф крейтов (`5 crates + 3 apps + tools/dumper`), 5.2. Четыре неблокирующих контура времени выполнения (Zero-Freeze Runtime), 5.3. Universal Mission Director, UI-модалки, Хабы и Взлом консолей, 5.4. Двухмасштабная навигация (`Indoor` vs `Open-World Landscape`) и `TabooMemory`, 5.5. Авто-модель способностей варфреймов и транспорта (`CapabilityModel`), 5.6. S-Curve Camera & Input Arbiter (`250 Гц`, `cam_accel <= 75 rad/s²`), 5. Детальная архитектура системы («Как строим»), Капсульный `EscapeSolver` + `3D TabooMemory` (гарантия 0 затупов) (+2 more)

### Community 44 - "ARCHITECTURE.md"
Cohesion: 0.22
Nodes (4): Considered Options, Hybrid World Model (Navigation Mesh + Two-Layer PhysX), Considered Options, Self-Contained Run Replays and Native `wf-replay` Viewer

### Community 45 - "Geometry"
Cohesion: 0.25
Nodes (17): bridge_point_reachable(), find_nearby_drop_opening(), has_portal_los(), locate_tas_floor(), MacroTarget, resolve_goal_on_component(), resolve_nav_corridor(), Option (+9 more)

### Community 46 - "off_mesh.rs"
Cohesion: 0.14
Nodes (15): lateral_yaw_redirect_curves_around_pillar_blocking_straight_arc(), BallisticPlan, dxz(), OffMeshKind, OffMeshLink, ParkourManeuver, Option, Self (+7 more)

### Community 47 - "RuntimeCoordinator"
Cohesion: 0.15
Nodes (14): ArcSlot, AtomicU64, RwLock, BrainStepOutput, ControlDirective, LoopTimingStats, RecordedInputState, Arc (+6 more)

### Community 48 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.20
Nodes (11): clear_los_range_m(), find_wormhole_target(), step_archwing_6dof(), norm3(), Default, Option, Self, Vec (+3 more)

### Community 50 - "MacroCorridorLock"
Cohesion: 0.18
Nodes (13): build_taboo_adjusted_hpa(), CorridorPortal, CorridorRebuildReason, MacroCorridor, MacroCorridorLock, make_tile(), monotonic_lock_advances_without_rebuilding_on_airfield_slides_or_minor_offsets(), portal_radius() (+5 more)

### Community 51 - "wf_spatial/src/lib.rs"
Cohesion: 0.15
Nodes (15): CombatMovementHint, dxz(), invert_affine_mat4(), nearest_forward_geom(), plan_three_tier(), Arc, Option, Send (+7 more)

### Community 52 - "map_render.rs"
Cohesion: 0.38
Nodes (11): draw_box(), draw_disc(), draw_line(), MapRenderInput, put_px(), render_topdown_png(), Option, Result (+3 more)

### Community 53 - "SceneDump"
Cohesion: 0.19
Nodes (15): TraceSample, binary_wfs2_scene_dump_roundtrips_visual_and_dynamic_primitives(), Fn, Option, Result, Self, String, Vec (+7 more)

### Community 54 - "ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта"
Cohesion: 0.33
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта

### Community 55 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 57 - "escape.rs"
Cohesion: 0.19
Nodes (17): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), EscapeManeuverKind, EscapeSolution, EscapeSolver, measure_trajectory_clearance(), norm3_or_fwd(), operator_profile_evaluates_void_sling_42_and_rejects_it_under_overhang(), quad_xz() (+9 more)

### Community 58 - "arbiter_scurve.rs"
Cohesion: 0.14
Nodes (11): CursorModeStepOutput, pose_basis_from_matrix(), Default, Option, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, TransitionGate (+3 more)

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

### Community 63 - "HeapItem"
Cohesion: 0.29
Nodes (7): HeapItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 64 - "NavSnap"
Cohesion: 0.16
Nodes (6): label_components(), NavSnap, Self, Vec, Tri, wfn2_roundtrip_preserves_ballistic_links_and_reads_legacy_wfn1()

### Community 67 - "CapabilitySnapshot"
Cohesion: 0.13
Nodes (12): default_capability_snapshot(), CapabilitySnapshot, FrameKind, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, Default (+4 more)

### Community 68 - "ArcSlot<T>"
Cohesion: 0.31
Nodes (6): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot<T>, Arc, Default, Self, T

### Community 70 - ".step"
Cohesion: 0.23
Nodes (6): FocusGuard, FocusStatus, InputBackend, RecordingInputBackend, Mutex, Send

### Community 71 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "capability_model_tests.rs"
Cohesion: 0.21
Nodes (6): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - "Object"
Cohesion: 0.18
Nodes (15): obj(), is_selected(), label(), Name, Object, project(), Rarity, Arc (+7 more)

### Community 78 - "eelog.rs"
Cohesion: 0.15
Nodes (19): EeLogEvent, EeLogParser, EeLogState, finish_since(), latest_state(), MissionOutcome, parse_u32_after_ci(), parser_emits_control_ready_endless_rotations_and_bounty_stages() (+11 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.25
Nodes (7): Combat & Loadout, Mission timing, Replay & Diagnostics, Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 81 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.27
Nodes (10): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation(), revive_and_capture_interact_gates() (+2 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 85 - "FastPose"
Cohesion: 0.47
Nodes (6): eye_fill_interpolator_wraps_shortest_yaw_and_fills_inter_frame_ticks(), EyeFillInterpolator, poses_distinct(), Option, wrap_pi(), FastPose

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 88 - "extract_grineer_observation"
Cohesion: 0.43
Nodes (7): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), GrineerObservation, GrineerPin, GrineerStep, solve_grineer_step()

### Community 89 - "TilePlacement"
Cohesion: 0.22
Nodes (9): dynamic_edge_penalty(), is_passable_void_mechanism(), RespawnPit, Instant, mul_row_mat4(), String, TilePlacement, DynamicObstacle (+1 more)

### Community 90 - "AsyncTileCache"
Cohesion: 0.12
Nodes (21): async_tile_cache_roundtrips_wfg2_wfn2_wfc1_without_blocking_caller(), AsyncTileCache, cache_worker_loop(), CachedTileEntry, Arc, AtomicU64, Drop, HashMap (+13 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.16
Nodes (24): analyze_modal_frame(), BitmapInfoHeader, CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), find_warframe_window() (+16 more)

### Community 93 - "Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)"
Cohesion: 0.09
Nodes (21): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Real-World Constraints, 4. Approaches Considered, 5.1 Workspace, Shared Prefactor & Release Packaging, 5.2 Layer 1 — Two-Level 3D Cost-to-Go & Exact PhysX Collision, 5.3 Layer 2 — Unified Multi-Mode Physics, EMA Calibrator & Hybrid Kinodynamic MPC, 5.4 Layer 3 (Milestone 2) — Persistent Per-`tile_hash` Kinodynamic Shortcut Cache (+13 more)

### Community 94 - "HudMissionControls"
Cohesion: 0.23
Nodes (9): draw_autopilot_mission_controls(), draw_autopilot_mission_controls_renders_headless_without_panic(), hack_mode_label(), hud_mission_controls_clamps_bounds_and_formats_badge(), HudMissionControls, Default, Self, String (+1 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "CapabilityModel"
Cohesion: 0.16
Nodes (10): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, Default, Option, Self (+2 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.08
Nodes (48): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+40 more)

### Community 98 - ".evaluate"
Cohesion: 0.26
Nodes (5): dot3(), normalize3(), sky_ray_field_enforces_terrain_clearance_floor_over_rising_hill(), sky_ray_field_steers_cleanly_around_cliff_pillar_under_2ms(), SkyRayField

### Community 99 - "minigames.rs"
Cohesion: 0.15
Nodes (21): corpus_oob_mask(), CorpusClick, CorpusSolution, HackController, HackOutput, HexCandidate, is_corpus_single_component(), is_corpus_solved() (+13 more)

### Community 100 - "InteractiveMarker"
Cohesion: 0.33
Nodes (11): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities(), RwLock (+3 more)

### Community 102 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 105 - "WalkCounters"
Cohesion: 0.29
Nodes (5): LoadoutPolicyDto, Default, Self, TuneParams, WalkCounters

### Community 106 - "TabooMemory"
Cohesion: 0.13
Nodes (14): dot3(), norm3_or_z(), Iterator, Option, Self, Vec, same_portal_edge(), seg_hits_cylinder() (+6 more)

### Community 107 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (32): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, find_forward_cave_portal(), GroundTrack, HeightMapGrid, inv_scale_point() (+24 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "taboo.rs"
Cohesion: 0.46
Nodes (7): LandingReject, LandingTargetKind, point_in_aabb(), Result, seg_hits_aabb(), validate_landing_zone(), validate_landing_zone_rejects_pits_and_missing_floor_unless_exempt()

### Community 110 - "scurve_arbiter_tests.rs"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "SpeedCalibrator"
Cohesion: 0.33
Nodes (3): Default, Self, SpeedCalibrator

### Community 118 - "Unified Feature-Edge Level Geometry Rendering and Visual Static Layer"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

### Community 120 - "Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)"
Cohesion: 0.20
Nodes (9): 1. Единые слои без дублирования, 2. Наглядный `Маршрут vs След` и отклонение, 3. Русский интерфейс, тёмная тема и Инспектор, Архитектура изменений, Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты), Зачем это нужно, Проверка готовности, Рассмотренные подходы (+1 more)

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
- **175 isolated node(s):** `MouseData`, `KeyData`, `MouseIn`, `KeyIn`, `MouseData` (+170 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **21 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `navmesh.rs`, `physx.rs`, `engine.rs`, `reader.rs`, `cache.rs`, `TasApp`, `plan_mpc`, `Nav`, `replay_3d.rs`, `loops.rs`, `level_render.rs`, `off_mesh.rs`, `RuntimeCoordinator`, `TasWorldRef`, `wf_spatial/src/lib.rs`, `map_render.rs`, `capability_model_tests.rs`, `TilePlacement`, `AsyncTileCache`, `.evaluate`, `tas_abilities_tests.rs`, `landscape/mod.rs`, `taboo.rs`, `.nearest_in_clear`?**
  _High betweenness centrality (0.130) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `navmesh.rs`, `TasApp`, `.locate`, `loops.rs`, `HpaGraph`, `world_shims.rs`, `TasPlanner`, `Geometry`, `off_mesh.rs`, `RuntimeCoordinator`, `TasWorldRef`, `MacroCorridorLock`, `wf_spatial/src/lib.rs`, `map_render.rs`, `NavSnap`, `TilePlacement`, `AsyncTileCache`, `taboo.rs`, `.nearest_in_clear`?**
  _High betweenness centrality (0.070) - this node is a cross-community bridge._
- **Why does `Memory` connect `physx.rs` to `reader.rs`, `vitals.rs`?**
  _High betweenness centrality (0.032) - this node is a cross-community bridge._
- **What connects `MouseData`, `KeyData`, `MouseIn` to the rest of the system?**
  _175 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `AsyncReplayWriter` be split into smaller, more focused modules?**
  _Cohesion score 0.06628621597892889 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `physx.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05690492713393477 - nodes in this community are weakly interconnected._
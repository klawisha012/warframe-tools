# Graph Report - warframe-tools  (2026-12-01)

## Corpus Check
- 117 files · ~269,158 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2935 nodes · 8024 edges · 130 communities (111 shown, 19 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 126 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `38e1c52c`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- async_writer.rs
- arbiter_scurve.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- replay_2d.rs
- navmesh.rs
- Geometry
- ReplayApp
- KeySequencer
- engine.rs
- reader.rs
- cache.rs
- TasApp
- replay.rs
- presets.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- dev_proto.rs
- Rust overlay
- PlanContext
- plan_mpc
- Nav
- replay_3d.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- loops.rs
- HpaGraph
- Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)
- level_render.rs
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- String
- replay_inspector.rs
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- .step
- abilities.rs
- TasAction
- vitals.rs
- 5. Camera Arbiter, Input Timing & Phase Transitions
- wf-dev/src/main.rs
- tas_core_tests.rs
- .evaluate
- TasPlanner
- 5. Детальная архитектура системы («Как строим»)
- ARCHITECTURE.md
- air_field.rs
- off_mesh.rs
- RuntimeCoordinator
- AsyncReplayWriter
- TasWorldRef
- Path
- wf_spatial/src/lib.rs
- map_render.rs
- world_shims.rs
- ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта
- capture_client_roi
- minigames_tests.rs
- 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)
- SCurveCameraArbiter
- ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- route.rs
- ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver
- .locate
- NavSnap
- 0015-unified-wf-dev-api-and-replay-diagnostics.md
- .default
- 6. PhysX Geometry, BVH & Query Performance
- ArcSlot<T>
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- .step
- PhysicsModel
- sig_scanner.py
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- 7. Multi-Layer Cache, Persistence & Startup
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- 2. Parkour Cadence & Corridor Speed
- eelog.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- tas_arbiter_combat_tests.rs
- Process
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- FastPose
- Domain Docs
- Single TAS-Only Core, Per-Medium Planners, and 20 Hz Maneuver Commitment
- capability_reader.rs
- Map2DState
- AsyncTileCache
- Angular Spring-Damper Camera Arbiter
- ui_vision.rs
- Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)
- TilePlacement
- 5. Дизайн по этапам
- CapabilityModel
- director/mod.rs
- AirField
- minigames.rs
- Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)
- AgentState
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- HeapItem
- TabooMemory
- landscape/mod.rs
- test_sig_scanner.py
- 1. Obstacle Clearance & Drop Recovery
- scurve_arbiter_tests.rs
- ExportTests
- cs2_export.py
- 4. Route Stability & Corridor Integrity
- LevelGeometry
- entity_dump.py
- 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)
- 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- ProcessDiscoveryTests
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- .build_with_surfaces
- ReplaySession
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan
- capability_model_tests.rs
- Win32InputBackend
- Ballistically Validated Takeoff Points Replacing Traversal Portals
- Per-Node 3D Wall Clearance Instead of Voxel Clearance Field
- extract_grineer_observation

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 114 edges
2. `Nav` - 106 edges
3. `HpaGraph` - 42 edges
4. `plan_mpc()` - 37 edges
5. `TasAction` - 37 edges
6. `room()` - 37 edges
7. `LevelGeometry` - 36 edges
8. `DecisionFrame` - 35 edges
9. `TilePlacement` - 35 edges
10. `SensedEntity` - 33 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `evaluate_live_mission()` --calls--> `is_selected()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_mem/src/lib.rs
- `run_elapsed()` --references--> `RunResponse`  [EXTRACTED]
  apps/wf-dev/src/main.rs → crates/wf_proto/src/dev_proto.rs
- `draw_2d_navmesh()` --calls--> `nearest_point_on_route()`  [INFERRED]
  apps/wf-replay/src/replay_2d.rs → crates/wf_replay/src/replay.rs
- `append_ballistic_links()` --calls--> `sample_ballistic_arc()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_spatial/src/off_mesh.rs

## Import Cycles
- None detected.

## Communities (130 total, 19 thin omitted)

### Community 0 - "async_writer.rs"
Cohesion: 0.18
Nodes (16): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), minimal_scene(), AtomicBool, AtomicU64, Default, Duration (+8 more)

### Community 1 - "arbiter_scurve.rs"
Cohesion: 0.14
Nodes (12): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Option, Self (+4 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "replay_2d.rs"
Cohesion: 0.14
Nodes (31): apply_click_to_seek(), build_2d_taboo_primitives(), click_to_seek_synchronizes_session(), compute_world_key(), deviation_color(), draw_2d_navmesh(), draw_2d_overlays(), draw_2d_taboo_zones() (+23 more)

### Community 4 - "navmesh.rs"
Cohesion: 0.17
Nodes (30): all_five_maneuver_chains_selected_fastest_first_and_exposed_on_nav_path_snap_and_offmesh(), balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), components_stay_apart_without_a_link(), disconnected_vertical_shaft_remains_reachable_and_nav_build_is_fast(), high_drop_is_one_way_down_and_nearest_prefers_same_floor(), lift(), optimize_path_centers_wall_hugging_corner_invariantly() (+22 more)

### Community 5 - "Geometry"
Cohesion: 0.06
Nodes (69): find_nearby_drop_opening(), xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box() (+61 more)

### Community 6 - "ReplayApp"
Cohesion: 0.12
Nodes (23): apply_theme(), inspected_key(), main(), propagate_inspected_change(), propagate_inspected_change_syncs_bidirectionally_and_clears(), ReplayApp, App, Context (+15 more)

### Community 8 - "engine.rs"
Cohesion: 0.06
Nodes (63): build_replay_records(), build_scene_dump(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg(), directive_slot(), evaluate_live_mission() (+55 more)

### Community 9 - "reader.rs"
Cohesion: 0.06
Nodes (93): obj(), is_selected(), label(), Name, Object, project(), Rarity, Arc (+85 more)

### Community 10 - "cache.rs"
Cohesion: 0.08
Nodes (65): active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance(), build_world_surfaces(), cache_root(), CacheRuntimeStats (+57 more)

### Community 11 - "TasApp"
Cohesion: 0.09
Nodes (32): Cmd, collect_hud_screen_segments(), configure_overlay_window(), hotkey(), hud_layer_style(), HudLevelCache, HudSegment, LuaObj (+24 more)

### Community 12 - "replay.rs"
Cohesion: 0.15
Nodes (30): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), BatchReport, d3_pos(), DecisionFrame, dyn_obs_fingerprint(), extract_events() (+22 more)

### Community 13 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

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
Nodes (99): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_tiles_stats(), build_trace_events(), build_trace_report() (+91 more)

### Community 20 - "PlanContext"
Cohesion: 0.21
Nodes (10): find_wormhole_target(), Option, generate(), Vec, generate(), Vec, PlanContext, Option (+2 more)

### Community 21 - "plan_mpc"
Cohesion: 0.44
Nodes (10): plan_mpc(), box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact() (+2 more)

### Community 22 - "Nav"
Cohesion: 0.13
Nodes (9): cell(), in_exempt_passage(), inside(), Nav, HashMap, HashSet, Option, static_link_clear() (+1 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.08
Nodes (85): add3(), append_aabb(), append_arc_probes(), append_arc_probes_clipped(), append_ballistic_links(), append_capsule_wireframe(), append_cross(), append_deviation_geometry() (+77 more)

### Community 25 - "loops.rs"
Cohesion: 0.11
Nodes (26): brain_runner_20hz_stays_within_55ms_budget_under_250ms_world_rebuild_and_multimb_replay_flush(), BrainStepOutput, ControlDirective, ensure_high_res_timer(), focus_guard_releases_all_held_keys_and_buttons_within_one_tick(), KeyData, LoopTimingStats, MouseData (+18 more)

### Community 26 - "HpaGraph"
Cohesion: 0.12
Nodes (22): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaClusterPath, HpaGraph (+14 more)

### Community 27 - "Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)"
Cohesion: 0.20
Nodes (10): 1. Замысел и цель рефакторинга (Intent & Why), 2. Цели, не-цели и анти-цели (Goals, Non-Goals, Anti-Goals), 3. Жёсткие ограничения (Constraints), 4. Рассмотренные подходы и выбор (Approaches), 6. Что остаётся на усмотрение разработчика при реализации (Left to the Builder), 7. Порядок безопасного рефакторинга (Phased Execution Roadmap), Анти-цели (Anti-Goals — что считается провалом даже при «рабочем» коде), Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`) (+2 more)

### Community 28 - "level_render.rs"
Cohesion: 0.15
Nodes (26): analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point(), floor_band_and_picking_and_project_clip_segment_work_accurately(), kind_name(), mul(), navmesh_emits_only_boundary_contours_without_internal_diagonals() (+18 more)

### Community 30 - "String"
Cohesion: 0.14
Nodes (25): BufWriter, analyze_replay_dir(), append_only_writer_recovers_after_crash_truncation(), current_git_rev(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dynamic_obstacles_fingerprint(), loads_legacy_wfscene_and_supports_2d_click_to_seek_and_events() (+17 more)

### Community 31 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 33 - ".step"
Cohesion: 0.14
Nodes (20): CursorModeStepOutput, pose_basis_from_matrix(), ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir() (+12 more)

### Community 34 - "abilities.rs"
Cohesion: 0.09
Nodes (10): AbilityBuildParams, DesyncCorrection, DesyncObserver, Default, Self, should_cancel_gauss_rush(), step_kdrive_turn(), wrap_pi() (+2 more)

### Community 35 - "TasAction"
Cohesion: 0.08
Nodes (28): CommitmentState, action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, interact_penalty(), is_near_combat(), mode_family() (+20 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "5. Camera Arbiter, Input Timing & Phase Transitions"
Cohesion: 0.29
Nodes (7): 5. Camera Arbiter, Input Timing & Phase Transitions, [x] H5.1: Reducing `BJ` key-pulse hold overlap (`Ctrl` -> `Space` gap `20ms`) cuts `Старт BJ` ground delay — ✅ PASS (score: 9/10 | already 20ms in KeyPulseQueue::enqueue_bj, 0 misfires), [x] H5.2: Keeping `W + Shift` held continuously through `BJ` / `AirRoll` / `GroundRoll` pulses prevents mid-corridor micro-decelerations — ✅ PASS (score: 9/10 | verified in hold_with_pulses + unit test), [x] H5.3: Pre-rotating camera toward the *next* route segment when `< 4.5m` from a corner while airborne lands already aligned (`bj_reject: unaligned < 100`) — ✅ PASS (score: 9/10 | unaligned=50, Sprint(turn)=62, cam_accel=59.1), [x] H5.4: Shortening `aim` -> `nav` camera handoff grace (`350ms -> 180ms`) resumes parkour immediately after Capture target downs — ✅ PASS (score: 9/10 | Probe #23 Capture [X]=6.5s, wh=0, bt=0), [x] H5.5: Holding `[X]` (`120ms`) and arriving at `stop_dist <= 1.85m` (instead of `1.15m`) cuts `Захват: захватить [X]` from `8.0s` to `<= 7.0s` — ✅ PASS (score: 9/10 | 6.9s, wh=0, bt=0, st=0), [x] H5.6: `cam_px_per_rad=420.0` calibration against actual Warframe FOV/sensitivity keeps `cam_accel` bounded without overshoot — ✅ PASS (score: 9/10 | Probe #22/#24 cam_accel max=58.0 rad/s² <= 72)

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.14
Nodes (48): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), build_tune_set_patch(), check(), director_cli_flags_build_tune_set_patch_and_validate_bounds(), DirectorCliFlags (+40 more)

### Community 40 - "tas_core_tests.rs"
Cohesion: 0.17
Nodes (15): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_escapes_corner_starting_contact_without_aimglide_freeze() (+7 more)

### Community 41 - ".evaluate"
Cohesion: 0.23
Nodes (5): dot3(), normalize3(), sky_ray_field_enforces_terrain_clearance_floor_over_rising_hill(), sky_ray_field_steers_cleanly_around_cliff_pillar_under_2ms(), SkyRayField

### Community 42 - "TasPlanner"
Cohesion: 0.19
Nodes (17): air_field_does_not_thrash_near_local_goal(), commitment_duration_s(), commitment_holds_action_across_20hz_ticks_and_interrupts_on_medium_change(), ControlDirective, distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), dynamics_signature(), heavy_landing_staggers_sprint_but_landing_cancel_preserves_momentum() (+9 more)

### Community 43 - "5. Детальная архитектура системы («Как строим»)"
Cohesion: 0.20
Nodes (10): 5.1. Чистая структура монорепозитория и граф крейтов (`5 crates + 3 apps + tools/dumper`), 5.2. Четыре неблокирующих контура времени выполнения (Zero-Freeze Runtime), 5.3. Universal Mission Director, UI-модалки, Хабы и Взлом консолей, 5.4. Двухмасштабная навигация (`Indoor` vs `Open-World Landscape`) и `TabooMemory`, 5.5. Авто-модель способностей варфреймов и транспорта (`CapabilityModel`), 5.6. S-Curve Camera & Input Arbiter (`250 Гц`, `cam_accel <= 75 rad/s²`), 5. Детальная архитектура системы («Как строим»), Капсульный `EscapeSolver` + `3D TabooMemory` (гарантия 0 затупов) (+2 more)

### Community 44 - "ARCHITECTURE.md"
Cohesion: 0.22
Nodes (4): Considered Options, Hybrid World Model (Navigation Mesh + Two-Layer PhysX), Considered Options, Self-Contained Run Replays and Native `wf-replay` Viewer

### Community 45 - "air_field.rs"
Cohesion: 0.22
Nodes (18): bridge_point_reachable(), dynamic_edge_penalty(), has_portal_los(), is_passable_void_mechanism(), locate_tas_floor(), MacroTarget, resolve_goal_on_component(), resolve_nav_corridor() (+10 more)

### Community 46 - "off_mesh.rs"
Cohesion: 0.19
Nodes (15): lateral_yaw_redirect_curves_around_pillar_blocking_straight_arc(), BallisticPlan, dxz(), OffMeshKind, OffMeshLink, ParkourManeuver, Option, Self (+7 more)

### Community 47 - "RuntimeCoordinator"
Cohesion: 0.21
Nodes (7): ArcSlot, AtomicU64, RwLock, Arc, Drop, JoinHandle, RuntimeCoordinator

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.08
Nodes (16): Box, AsyncReplayWriter, IncidentRecord, ReplayEvent, ReplaySender, Arc, Drop, JoinHandle (+8 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.20
Nodes (12): clear_los_range_m(), step_archwing_6dof(), step_mpc_branch(), norm2(), norm3(), Default, Option, Self (+4 more)

### Community 50 - "Path"
Cohesion: 0.14
Nodes (17): TraceSample, dir_size_bytes(), binary_wfs2_scene_dump_roundtrips_visual_and_dynamic_primitives(), Fn, Option, Result, Self, String (+9 more)

### Community 51 - "wf_spatial/src/lib.rs"
Cohesion: 0.14
Nodes (15): CombatMovementHint, dxz(), invert_affine_mat4(), nearest_forward_geom(), plan_three_tier(), Arc, Option, Send (+7 more)

### Community 52 - "map_render.rs"
Cohesion: 0.38
Nodes (11): draw_box(), draw_disc(), draw_line(), MapRenderInput, put_px(), render_topdown_png(), Option, Result (+3 more)

### Community 53 - "world_shims.rs"
Cohesion: 0.20
Nodes (13): blocks_view(), compute_for_test(), DummyRoute, foreground_pid(), game_focused(), key_name(), pressed_key(), HashSet (+5 more)

### Community 54 - "ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта"
Cohesion: 0.33
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта

### Community 55 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 57 - "11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)"
Cohesion: 0.08
Nodes (25): 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore), [ ] H11.19: Railing-hop `Jump` in `downed_stop` Capture `[X]` (`speed < 0.8 && (wait_s >= 1.2 || stop_dy > 1.0)`) + moving Melee `[E]` approach during `combat_target` (`stop_dist > 1.0`) — ⏳ IN_PROGRESS, [x] H11.10: Fix `ballistic_arc_check_with_dynamic` floor-clip (`y+0.34 -> y+0.48`), widen `straight_run` chord re-anchor (`2.0 -> 2.8m`), widen airborne-only corner pre-rotation (`5.0 -> 7.0m`), and add `50ms` `vy_ground` window — ⚠️ PARTIAL (score: 7/10 | Run #2 improved to 87.92s with Захват: эвакуация 55.9s wh=0 bt=0, Capture [X] 6.6-8.0s clean, but AirRoll/BJ still 54% because cam_forward 16m raycast crushed bj_clear on slight 12-18° angles, and Run #3 hit extraction_lost=44 outside 14m snap), [x] H11.11: Limit `cam_forward` launch clearance check to `4.5m` (clamp only if `!cam_ceil` or `< 3.6m`) + widen `exit_comp` snap to `30.0m` — ⚠️ PARTIAL (score: 7/10 | AirRoll/BJ jumped 54%->77.6%, ground dropped to 26% in #1, close_block 3.9s in #1, Run #2 89.5s gameplay with Захват: эвакуация bt=0, but Run #3 hit extraction_lost=59 with selected.len()==2), [x] H11.12: Smooth 36° doorway centering in `avoid_obstacles_3d` + `air_roll_after_ms = 145` + generalized `pcomp -> tcomp` 30m snap — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete with wh=0/0/0, Run #2 98.06s zero-incident wh=0 bt=0 stuck=0.2s, but air_roll_after_ms=145 dropped AirRoll/BJ 77.6%->60.9% and 7m pre-rotation raised unaligned=504), [x] H11.13: Rhythmic Speed-Slide (`260ms` Ctrl / `260ms` Sprint) on ground Sprint & turns + revert `air_roll_after_ms = 90` and airborne pre-rotation `5.0m` — ✅ PASS (score: 8/10 | 3/3 mission_complete, 87.59s on 1048m and 93.03s on 1163m with bt=1 stuck=0.2s, AirRoll/BJ=84.7% in #2, Capture [X] 6.6-6.9s, no_route=0.0s, wall_clips=4), [x] H11.14: Calibrate `cam_px_per_rad = 650.0` + flat-corridor `BJ -> AirRoll -> DJ` (`>= 14m`) + Speed-Slide from `4.2 m/s` — ❌ FAIL (score: 3/10 | cam_px_per_rad=650 overshot camera and flat DJ=23-26 hit lintels -> wh=5, AirRedirect=27-43, close_block=18.0s; Run #2 hit extraction_lost=33 on disconnected room > 30m from ecomp), [x] H11.15: Revert `H11.14` regressions + `router.rs` `frontier_goal` fallback for disconnected tiles + `cam_omega=26.5, cam_max_vel=13.8` (`<= 72 rad/s²`) + `280/180ms` Speed-Slide — ✅ PASS (reliability: 3/3 mission_complete, 0 extraction_lost, 0.0s no_route, AirRoll/BJ=80.4%, AirRedirect=6 in #1; gameplay 92.64s / 164.31s / 98.59s) (+17 more)

### Community 58 - "SCurveCameraArbiter"
Cohesion: 0.18
Nodes (4): Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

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

### Community 63 - ".locate"
Cohesion: 0.28
Nodes (13): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), d3(), free_drop_links_a_ledge_to_the_floor_below(), level_links_connect_floors_and_doors(), path_goes_around_a_wall_instead_of_through_it(), path_in_an_open_room_is_straight() (+5 more)

### Community 64 - "NavSnap"
Cohesion: 0.14
Nodes (6): label_components(), NavSnap, Self, Vec, Tri, wfn2_roundtrip_preserves_ballistic_links_and_reads_legacy_wfn1()

### Community 66 - ".default"
Cohesion: 0.28
Nodes (3): PxPerRadCalibrator, Default, Self

### Community 67 - "6. PhysX Geometry, BVH & Query Performance"
Cohesion: 0.10
Nodes (21): 6. PhysX Geometry, BVH & Query Performance, [~] H6.10: Parallelizing cold `Mesh::new(tris)` BVH builds across cores with `rayon` — 🚧 BLOCKED (requires empty-cache cold load harness; `H7.2`+`H7.3` RAM cache makes repeat loads `< 1ms`), [~] H6.11: Batching `NpActor` header read (`0x08..0xAC`) into one RPM in `read_actor()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.12: Caching known `T_STATIC` actor pointers from `StaticWatch` for `read_dynamic_near()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.13: Increasing `read_dynamic_near()` polling rate from `1 Hz` to `5–10 Hz` — 🚧 BLOCKED (depends on `H6.12`; `door_wait` already `0.2–1.0s` via `H1.4a`), [~] H6.14: Precomputing `inv_q` and `inv_scale` on `Shape` — 🚧 BLOCKED (requires `.wfscene` scaled-mesh micro-benchmark harness), [~] H6.16: Separating `Shape` world AABBs (`lo`, `hi`) into a contiguous SoA array — 🚧 BLOCKED (requires `.wfscene` 2000-shape micro-benchmark harness), [~] H6.19: Filtering out-of-bounds static PhysX shapes during `Geometry::from_shapes` — 🚧 BLOCKED (requires passing `TilePlacement` AABBs into `Geometry::read` pipeline) (+13 more)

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

### Community 75 - "7. Multi-Layer Cache, Persistence & Startup"
Cohesion: 0.10
Nodes (21): 7. Multi-Layer Cache, Persistence & Startup, [~] H7.11: Compressing `WFM1` (`meshes/*.bin`) and `WFC1` (`clearance/*.bin`) with `LZ4` (`lz4_flex`) shrinks disk footprint — 🚧 BLOCKED (requires adding external `lz4_flex` crate to `Cargo.toml`), [~] H7.13: Implementing true LRU eviction (updating file `mtime` on cache hit) — 🚧 BLOCKED (requires `filetime` crate or Win32 `SetFileTime` wrapper), [~] H7.14: Caching an in-memory `HashSet<String>` of existing cache keys per directory — 🚧 BLOCKED (requires cold-miss syscall bench; `H7.2`/`H7.3` RAM cache already serves warm hits with 0 syscalls), [~] H7.15: Offloading disk saves to a bounded background writer channel — 🚧 BLOCKED (requires shutdown flush hook in `main.rs`; `H7.9`/`H7.18` already made saves atomic), [~] H7.17: Storing `Mesh` in `WFM1` as indexed `(verts, tris)` — 🚧 BLOCKED (breaks existing `WFM1` disk cache corpus format; needs `WFM2` migration), [~] H7.19: Deriving `BUILD_TAG` dynamically from `Warframe.x64.exe` PE header — 🚧 BLOCKED (requires plumbing live PE timestamp before `cache_root()` init), [~] H7.1: Replacing `SHA-256` in `hash_hex16()` with `xxh3` / `blake3` — 🚧 BLOCKED (requires external crate + invalidates existing disk cache hashes) (+13 more)

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - "2. Parkour Cadence & Corridor Speed"
Cohesion: 0.10
Nodes (20): 2. Parkour Cadence & Corridor Speed, [x] H2.10: Widening flat-corridor `align_thresh` (`0.80 -> 0.72` = 44°) when `bj_clear >= 10m` launches BJs 1-2 ticks sooner out of turns — ✅ PASS (score: 9/10 | unaligned 224->50, Sprint(turn) 373->62, AirRedirect=9), [x] H2.11: Executing `Landing Slide` (`Ctrl` tap) on fast `BJ -> AirRoll` landings (`drop > 2.2m || speed > 16 m/s`) — ❌ FAIL (skipped: adds 160ms Recovery dead-time vs `grounded_ticks >= 1` instant next BJ), [x] H2.12: Triggering `Double Jump` on vertical climbs (`climb_dy > 2.2m`) at `vel[1] <= 3.0` (instead of `1.5`) clears high Void balconies on attempt #1 — ✅ PASS (score: 8/10 | Probe #23 wh=0, bt=1, DJ=0 misfires), [x] H2.13: Reducing `ceil_min_clear` (`1.50 -> 1.35m`) + tightening `arc_max_dist_m` (`5.0 -> 4.4m`) unlocks flat BJs under Orokin door arches without head-bonking — ✅ PASS (score: 9/10 | baked in dev_proto.rs, Probe #23 wh=0, AirRoll/BJ=80.7%), [x] H2.14: Re-anchoring `straight_run()` across `< 1.2m` micro-stubs (`bend <= 60°`) + `H2.13` (`ceil_min_clear=1.35, arc_max_dist_m=4.4`) cuts `Sprint (turn)` and `bj_clear` — ✅ PASS (score: 8/10 | ceil_low 157->0, bj_clear 438->236, AirRedirect=10), [x] H2.15: Cutting ground dead-time between BJs (`lintel ray 1.75->1.52m`, `grounded_ticks >= 1`, `GroundRoll Recovery 140->80ms`) lifts parkour cadence and cuts `ceil_low` — ✅ PASS (score: 9/10 | AirRoll/BJ=80.7–84.0%, Evac=31.2s, wh=0), [x] H2.1: Raising `AirRoll/BJ` ratio >= 70% cuts 10-15s across Capture + Evacuation — ❌ FAIL (score: 4/10 | AirRoll=6/35=17%, Evac=12.5 m/s) (+12 more)

### Community 78 - "eelog.rs"
Cohesion: 0.14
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

### Community 88 - "capability_reader.rs"
Cohesion: 0.10
Nodes (44): cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), default_capability_snapshot() (+36 more)

### Community 89 - "Map2DState"
Cohesion: 0.20
Nodes (8): clearance_color(), ColorMode2D, level_geometry_caching_and_2d_picking(), Map2DState, Default, Self, analyze_path_clearance(), ClearanceClass

### Community 90 - "AsyncTileCache"
Cohesion: 0.12
Nodes (21): async_tile_cache_roundtrips_wfg2_wfn2_wfc1_without_blocking_caller(), AsyncTileCache, cache_worker_loop(), CachedTileEntry, Arc, AtomicU64, Drop, HashMap (+13 more)

### Community 92 - "ui_vision.rs"
Cohesion: 0.16
Nodes (25): analyze_modal_frame(), BitmapInfoHeader, CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_narmer_observation() (+17 more)

### Community 93 - "Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)"
Cohesion: 0.09
Nodes (21): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Real-World Constraints, 4. Approaches Considered, 5.1 Workspace, Shared Prefactor & Release Packaging, 5.2 Layer 1 — Two-Level 3D Cost-to-Go & Exact PhysX Collision, 5.3 Layer 2 — Unified Multi-Mode Physics, EMA Calibrator & Hybrid Kinodynamic MPC, 5.4 Layer 3 (Milestone 2) — Persistent Per-`tile_hash` Kinodynamic Shortcut Cache (+13 more)

### Community 94 - "TilePlacement"
Cohesion: 0.26
Nodes (8): WorldSnapshot, RespawnPit, Self, mul_row_mat4(), String, TilePlacement, DynamicObstacle, WorldClearance

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "CapabilityModel"
Cohesion: 0.15
Nodes (10): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, Default, Option, Self (+2 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.06
Nodes (58): draw_autopilot_mission_controls(), draw_autopilot_mission_controls_renders_headless_without_panic(), hack_mode_label(), hud_mission_controls_clamps_bounds_and_formats_badge(), HudMissionControls, Default, Self, String (+50 more)

### Community 99 - "minigames.rs"
Cohesion: 0.14
Nodes (22): corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerStep, HackController, HackOutput, HexCandidate, is_corpus_single_component() (+14 more)

### Community 100 - "Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)"
Cohesion: 0.20
Nodes (9): 10. Ukko gameplay time across consecutive layouts, 15. Dual-Scale Lock-Free Autopilot Greenfield Refactoring (ADR-0017..0019, Issues #59–#68), 3. Capture Target Engagement & TTK, Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²), [x] H15.1: 5-Crate Root Workspace + Lock-Free 4-Loop Runtime + `MacroCorridorLock` + Capsule `EscapeSolver`/`TabooMemory` + `4x4 km` `TerrainSkyRouter` + `CapabilityModel` + `MissionDirector` + `HackController`/`ui_vision` — ✅ PASS OFFLINE & REPLAY-GEOMETRY (score: 9.5/10 | 228 Rust + 17 Python tests green with `-D warnings`, real replay hotspots `f0866f6527ca` & `1e709a3ee931` escaped cleanly with `rebuilds <= 25` & `cam_accel <= 75 rad/s²`; live `Warframe.x64.exe` bench pending game launch), [x] H3.1: Closing to <= 16m before firing keeps `aiming <= 5.0s` — ❌ FAIL (score: 3/10 | Capture=94.5s, aiming=22.0s, melee=12.3s), [x] H3.1a: Capture fire range `<= 10.0m` + LMB suppression during `< 2.4m` melee `[E]` cuts Capture to `<= 35.0s` — ❌ FAIL (score: 5/10 | Capture=92.2s, aiming=11.5s, melee<3s), [x] H3.1b: Airborne Capture fire `<= 20.0m` + grounded `<= 12.0m` + moving melee `< 2.6m` cuts Capture (`цель + [X]`) to `<= 35.0s` — ✅ PASS (score: 9/10 | Цель=34.3s 12.1m/s, aiming=3.2s, wh=0, bt=0) (+1 more)

### Community 102 - "AgentState"
Cohesion: 0.24
Nodes (5): chasm_penalty(), AgentState, Default, Self, SpeedCalibrator

### Community 105 - "HeapItem"
Cohesion: 0.28
Nodes (6): HeapItem, Eq, Ord, Ordering, PartialEq, PartialOrd

### Community 106 - "TabooMemory"
Cohesion: 0.05
Nodes (51): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), EscapeManeuverKind, EscapeSolution, EscapeSolver, measure_trajectory_clearance(), norm3_or_fwd(), operator_profile_evaluates_void_sling_42_and_rejects_it_under_overhang(), quad_xz() (+43 more)

### Community 107 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (31): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, find_forward_cave_portal(), GroundTrack, HeightMapGrid, inv_scale_point() (+23 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "1. Obstacle Clearance & Drop Recovery"
Cohesion: 0.17
Nodes (12): 1. Obstacle Clearance & Drop Recovery, [x] H1.1: Balcony-railing drop jump (`down && close_block/chest_wall`) + stuck `close_block` jump eliminates -7.5s/-24.8s traps on live Ukko — ❌ FAIL (score: 2/10 | 45.8s focus_lost, stuck=44.2s), [x] H1.1a: Unconditional stuck-escape (`Jump` at >=450ms + lateral sidestep/roll at >=900ms under low ceiling) eliminates non-dead-end snags without backtracking — ✅ PASS (score: 8/10 | stuck=0.0-2.1s, wh=0, bt=0, no_route=0.0s), [x] H1.2: Moving self-revive `[X]` outside `if dead_end` (trigger on `d3 < 0.15m` for `>= 2.8s`) recovers from open-room deaths in ~5s instead of hanging 42.8s — ❌ FAIL (score: 4/10 | 60.7s stuck_timeout during Capture [X] at 0.60m), [x] H1.2a: Holding `[X]` for 2.2s inside `interact_capture` after 7.5s stall recovers from deaths during Capture `[X]` — ❌ FAIL (score: 6/10 | revived via `[X]`, but died 6.2m away first and ran out of bleed timer), [x] H1.2b: Universal 4.5s immobile `[X]` self-revive in `ожидание маршрута` + 5.5s `interact_capture` fallback recovers from deaths anywhere in <= 8s — ✅ PASS (score: 8/10 | Capture [X]=10.3s, wh=0, bt=0, cam_accel=58.0), [x] H1.3: Suppressing `Bullet Jump` / `Jump` inside active `MovingPlatform` (Void elevator shafts) prevents mid-shaft ceiling snags (`-18.9s` capture/evac trap) — ✅ PASS (score: 8/10 | implemented in walk_core.rs, Probe #23 wh=0, bt=1), [x] H1.4: Lowering `door_wait_gap_m` (`2.3m -> 1.7m`) cuts `door_wait` from `3.6s` to `<= 1.5s` without door-leaf collisions — ✅ PASS (score: 9/10 | door_wait=0.7s, wh=0 on doors) (+4 more)

### Community 110 - "scurve_arbiter_tests.rs"
Cohesion: 0.33
Nodes (6): matrix_from_yaw_pitch(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "4. Route Stability & Corridor Integrity"
Cohesion: 0.17
Nodes (12): 4. Route Stability & Corridor Integrity, [~] H4.4: Penalizing elevator-shaft links (`+25m` virtual cost when non-elevator stair/drop path exists) avoids slow elevator rides — 🚧 BLOCKED (requires elevator-shaft `LinkBox` tag in `nav.rs`; `H1.3` already suppresses mid-shaft BJ/Jump), [x] H4.10: Widening `dyn_target_drift_m` (`5.0 -> 7.5m`) and `dyn_replan_ms` (`650 -> 900ms`) during fleeing Capture target chase stabilizes `Dynamic Route` — ✅ PASS (score: 8/10 | baked in dev_proto.rs, Probe #23 wh=0, bt=1), [x] H4.11: Pre-computing `Clearance Field` with RAM cache + parallel warm load + player-distance cold ordering (`H7.3/H7.6/H7.7`) removes nav-rebuild frame stalls — ✅ PASS (score: 9/10 | implemented in cache.rs, 96+53 tests green), [x] H4.1: Skipping unnecessary `Dynamic Route` `route_gen` resets in `walk.rs` cuts `route_refreshes` from 70 to `<= 20` — ✅ PASS (score: 9/10 | refreshes=19, no_route=0.0s, cam_accel=58.0), [x] H4.2: Eliminating `wall_clips=12..14` seen in `trace summary` via stricter PhysX capsule pruning (`corridor_sweep` stair lift `0.55m` + `guard_corridor_integrity` centering) — ✅ PASS (score: 8/10 | wall_clips 13->7, Probe #24 wh=0, Evac bt=0), [x] H4.3: Pushing funnel-smoothed corner waypoints along `Clearance Field` gradient stops doorframe shoulder clipping on 90° Void turns — ✅ PASS (score: 9/10 | center_waypoints active in nav.rs + guard_corridor_integrity, Probe #24 wh=0), [x] H4.5: Raising `static_off_corridor_m` (`7.5 -> 10.0m`) cuts mid-mission `route_rebuilds` and eliminates `ожидание маршрута` — ✅ PASS (score: 9/10 | Probe #23 no_route=0.0s, ожидание маршрута=0) (+4 more)

### Community 114 - "LevelGeometry"
Cohesion: 0.27
Nodes (14): cross(), dot(), FeatureEdge, HeightCell, LayerKind, LevelGeometry, NavContour, normalize() (+6 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)"
Cohesion: 0.17
Nodes (12): 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses), [x] H8.10: `avoid_obstacles` deflecting `steered_xz` while `look_pt` remains on raw route and `ahead()` aiming through corner walls into doorframes causes `close_block=4.3s` and repeated heading corrections — ✅ PASS (score: 9/10 | close_block 4.3s->0.1s, AirRedirect 11->1, wh=0), [x] H8.10a: Upgrading `H8.10` corner clamp to `corridor_sweep(player, goal, 0.42)` + suppressing `BJ` into closed `DoorLeaf < 5.5m` (`H1.4a`) eliminates Probe #20 doorframe/arch snags (`-10.4s`, `-9.9s`) — ✅ PASS (score: 9/10 | close_block 18.6->1.8s, door_wait 1.5->0.2s, wh=0), [x] H8.1: [PRIORITY] `is_dead_end()` casts `±60°` rays toward `out.goal` (`ahead` 7.6m around corners, through walls) instead of the immediate waypoint `route_pts[s+1]`, causing false `dead_end -> Backtrack (Обход 360°)` + bogus `avoid_zone` in valid doorways — ✅ PASS (score: 9/10 | Probe #18 bt=0, Probe #21 Evac bt=0 wh=0), [x] H8.2: [PRIORITY] `H5.3` airborne corner pre-rotation (`!inp.grounded && end_dxz < 4.5m -> look at pts[s+2]`) snaps `look_pt` BACK to segment `s` on the first grounded tick, causing back-and-forth camera whip (`cam_accel max=92.5 rad/s²`) and extra turns — ✅ PASS (score: 9/10 | cam_accel max 92.5->64.8, Sprint(turn) 288->41, unaligned 110->14), [x] H8.3: [PRIORITY] `LockedLeg::from_route` leaves `pts[0]` behind player when `corridor_sweep(player, pts[1], 0.36)` clips a doorframe, and `engine.reset_leg()` clears `min_tail = None`, pulling the bot backward on route refreshes (`route_refreshes=123`) — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0, 0 backward snaps), [x] H8.4: [PRIORITY] `no_route_since >= 900ms` (`route_broken`) and `no_progress` (`1300ms` instant `backtrack_after_ms` clamp) trigger premature `Backtrack` before lateral sidestep/jump escape finishes — ✅ PASS (score: 9/10 | Probe #23 bt=1, no_route=0.0s, stuck=0.1s), [x] H8.5: [PRIORITY] `nav.rs` `guard_corridor_integrity` falls back to raw zigzag navmesh centroids and `simplify_with_clearance` stops merging gentle bends, producing unnecessary micro-turns — ✅ PASS (score: 8/10 | AirRoll/BJ=80.7%, Evac=31.2s, wh=0, bt=1) (+4 more)

### Community 117 - "9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry"
Cohesion: 0.33
Nodes (6): 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry, [ ] H9.2a: Adding head-height (`+1.65m`) ray to `best_open_dir()` prevents wedging deeper under sloped staircase overhangs (`tile=f1cc963b218b0971`) — ⏳ TODO, [x] H9.1: Widening `straight_run()` gentle-bend tolerance (`cos >= 0.766` = 40°, stub re-anchor `< 2.0m`) cuts `Sprint (turn)` (`506 -> <= 260`) — ✅ PASS (score: 9/10 | Sprint(turn) 506->184, unaligned 346->128, wh=0), [x] H9.2: Upgrading `best_open_dir()` (knee-height `+0.35m` ray, `bias * 1.5`, camera turn in `bt.escape`) eliminates `attempt=8..35` repeat backtrack loops — ❌ FAIL (score: 4/10 | Probe #27 #2/2 still hit attempt=20 under sloped staircase overhang on tile f1cc963b218b0971), [x] H9.3: Filtering teleport/cutscene speed spikes (`> 45 m/s`) in `wf-dev` trace summary/report restores accurate `avg_speed` / `max_speed` telemetry — ✅ PASS (score: 10/10 | max_speed 25355->37.2 m/s, realistic avg_speed 9.0 m/s), [x] H9.4: Excluding extraction cutscene (`extracting && stop_dist < 6.0m && spd < 0.8`) from `close_block`/`slow` time-loss accounting removes the fake `-10.2s [close_block]` hole on Liset dock — ✅ PASS (score: 10/10 | -10.2s Liset hole gone in Probe #27 Run #1)

### Community 118 - "Unified Feature-Edge Level Geometry Rendering and Visual Static Layer"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

### Community 120 - "Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)"
Cohesion: 0.20
Nodes (9): 1. Единые слои без дублирования, 2. Наглядный `Маршрут vs След` и отклонение, 3. Русский интерфейс, тёмная тема и Инспектор, Архитектура изменений, Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты), Зачем это нужно, Проверка готовности, Рассмотренные подходы (+1 more)

### Community 121 - ".build_with_surfaces"
Cohesion: 0.48
Nodes (3): LinkBox, RawMesh, Arc

### Community 125 - "Детали изменений (`walk_core.rs` + `dev_proto.rs`)"
Cohesion: 0.20
Nodes (9): 1. Честная геометрия прямой в `straight_run()`, 2. Удержание оси маршрута (Cross-Track / Stanley-коррекция + умный `lookahead`), 3. Жёсткие и понятные ворота `Maneuver Planner`, 4. Проверка и валидация, Детали изменений (`walk_core.rs` + `dev_proto.rs`), Дизайн: Точное следование `Route` и пересмотр `Maneuver Planner` (Вариант A), Проблема (по данным реальных прогонов), Рассмотренные подходы (+1 more)

### Community 127 - "Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan

### Community 128 - "capability_model_tests.rs"
Cohesion: 0.21
Nodes (6): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec

### Community 131 - "Ballistically Validated Takeoff Points Replacing Traversal Portals"
Cohesion: 0.50
Nodes (3): Ballistically Validated Takeoff Points Replacing Traversal Portals, Consequences, Considered Options

### Community 133 - "Per-Node 3D Wall Clearance Instead of Voxel Clearance Field"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

### Community 134 - "extract_grineer_observation"
Cohesion: 0.53
Nodes (6): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), GrineerObservation, GrineerPin, solve_grineer_step()

## Knowledge Gaps
- **308 isolated node(s):** `MouseData`, `KeyData`, `MouseIn`, `KeyIn`, `MouseData` (+303 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **19 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `capability_model_tests.rs`, `replay_2d.rs`, `navmesh.rs`, `engine.rs`, `reader.rs`, `cache.rs`, `TasApp`, `plan_mpc`, `Nav`, `replay_3d.rs`, `loops.rs`, `TasAction`, `.evaluate`, `air_field.rs`, `off_mesh.rs`, `TasWorldRef`, `wf_spatial/src/lib.rs`, `map_render.rs`, `Map2DState`, `AsyncTileCache`, `TilePlacement`, `TabooMemory`, `landscape/mod.rs`, `.build_with_surfaces`?**
  _High betweenness centrality (0.114) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `navmesh.rs`, `Geometry`, `TasApp`, `loops.rs`, `HpaGraph`, `level_render.rs`, `TasPlanner`, `air_field.rs`, `off_mesh.rs`, `TasWorldRef`, `wf_spatial/src/lib.rs`, `map_render.rs`, `world_shims.rs`, `.locate`, `NavSnap`, `AsyncTileCache`, `TilePlacement`, `TabooMemory`, `.build_with_surfaces`?**
  _High betweenness centrality (0.051) - this node is a cross-community bridge._
- **Why does `Memory` connect `Geometry` to `reader.rs`, `vitals.rs`?**
  _High betweenness centrality (0.029) - this node is a cross-community bridge._
- **What connects `MouseData`, `KeyData`, `MouseIn` to the rest of the system?**
  _308 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `arbiter_scurve.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.14015151515151514 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `replay_2d.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.14366998577524892 - nodes in this community are weakly interconnected._
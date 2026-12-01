# Graph Report - warframe-tools  (2026-12-01)

## Corpus Check
- 135 files · ~330,713 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3663 nodes · 7188 edges · 122 communities (105 shown, 17 thin omitted)
- Extraction: 99% EXTRACTED · 1% INFERRED · 0% AMBIGUOUS · INFERRED: 84 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `a4576592`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- warframe_x64_exe.zig
- map_render.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- 2. Parkour Cadence & Corridor Speed
- WarframeX64Exe
- physx.rs
- replay.rs
- KeySequencer
- engine.rs
- reader.rs
- cache.rs
- TasApp
- replay_2d.rs
- scenarios/mod.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- dev_proto.rs
- Rust overlay
- contracts.rs
- TasAction
- Nav
- replay_3d.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- dev_api.rs
- HpaGraph
- Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)
- level_render.rs
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- ReplayApp
- 4. Route Stability & Corridor Integrity
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- 6. PhysX Geometry, BVH & Query Performance
- abilities.rs
- plan_mpc
- vitals.rs
- navmesh.rs
- wf-dev/src/main.rs
- tas_core_tests.rs
- LevelGeometry
- DynamicObstacle
- 5. Детальная архитектура системы («Как строим»)
- ARCHITECTURE.md
- Geometry
- off_mesh.rs
- .locate
- replay_inspector.rs
- TasWorldRef
- presets.rs
- Map2DState
- Vec
- String
- ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта
- AirField
- 7. Multi-Layer Cache, Persistence & Startup
- 1. Obstacle Clearance & Drop Recovery
- .nearest_in_clear
- ADR-0019: Универсальный MissionDirector, авто-модель способностей/транспорта и S-Curve Arbiter
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- route.rs
- ADR-0018: Lock-Free контуры реального времени, Dual-Scale навигация и капсульный EscapeSolver
- world_shims.rs
- PhysicsModel
- 0015-unified-wf-dev-api-and-replay-diagnostics.md
- AgentState
- PhysxDll
- physx_dll.zig
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)
- wf_proto
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- WalkCounters
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- eelog.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- offsets.zig
- offsets.cs
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- README.md
- Domain Docs
- Single TAS-Only Core, Per-Medium Planners, and 20 Hz Maneuver Commitment
- 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)
- Angular Spring-Damper Camera Arbiter
- Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)
- 5. Дизайн по этапам
- 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- entity_dump.py
- warframe-tools-dumper
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- 5. Camera Arbiter, Input Timing & Phase Transitions
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan
- Ballistically Validated Takeoff Points Replacing Traversal Portals
- Per-Node 3D Wall Clearance Instead of Voxel Clearance Field

## God Nodes (most connected - your core abstractions)
1. `WarframeX64Exe` - 721 edges
2. `Nav` - 92 edges
3. `Geometry` - 84 edges
4. `room()` - 37 edges
5. `LevelGeometry` - 36 edges
6. `HpaGraph` - 32 edges
7. `plan_mpc()` - 31 edges
8. `KeySequencer` - 30 edges
9. `DynamicObstacle` - 30 edges
10. `TasAction` - 29 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `run_elapsed()` --references--> `RunResponse`  [EXTRACTED]
  apps/wf-dev/src/main.rs → crates/wf_proto/src/dev_proto.rs
- `draw_2d_navmesh()` --calls--> `nearest_point_on_route()`  [INFERRED]
  apps/wf-replay/src/replay_2d.rs → crates/wf_replay/src/replay.rs
- `append_ballistic_links()` --calls--> `sample_ballistic_arc()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_spatial/src/off_mesh.rs
- `draw_3d_viewport()` --calls--> `dynamic_obstacles_fingerprint()`  [INFERRED]
  apps/wf-replay/src/replay_3d.rs → crates/wf_replay/src/replay.rs

## Import Cycles
- None detected.

## Communities (122 total, 17 thin omitted)

### Community 0 - "warframe_x64_exe.zig"
Cohesion: 0.00
Nodes (723): AccessibilityAvatarHighlight, ActionFigurePlaceableAreaTrigger, AdultOperatorCHelmetCinClosedClothSkeletalCloth, AdultOperatorCPonchoBackClothMaleSkeletalCloth, AdultOperatorCPonchoClothFemaleClothSkeletalCloth, AdultOperatorCPonchoDangleClothMaleSkeletalCloth, AdultOperatorCPonchoFrontClothFemaleSkeletalCloth, AdultOperatorCShoulderPadLClothFemaleSkeletalCloth (+715 more)

### Community 1 - "map_render.rs"
Cohesion: 0.38
Nodes (11): draw_box(), draw_disc(), draw_line(), MapRenderInput, put_px(), render_topdown_png(), Option, Result (+3 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "2. Parkour Cadence & Corridor Speed"
Cohesion: 0.10
Nodes (20): 2. Parkour Cadence & Corridor Speed, [x] H2.10: Widening flat-corridor `align_thresh` (`0.80 -> 0.72` = 44°) when `bj_clear >= 10m` launches BJs 1-2 ticks sooner out of turns — ✅ PASS (score: 9/10 | unaligned 224->50, Sprint(turn) 373->62, AirRedirect=9), [x] H2.11: Executing `Landing Slide` (`Ctrl` tap) on fast `BJ -> AirRoll` landings (`drop > 2.2m || speed > 16 m/s`) — ❌ FAIL (skipped: adds 160ms Recovery dead-time vs `grounded_ticks >= 1` instant next BJ), [x] H2.12: Triggering `Double Jump` on vertical climbs (`climb_dy > 2.2m`) at `vel[1] <= 3.0` (instead of `1.5`) clears high Void balconies on attempt #1 — ✅ PASS (score: 8/10 | Probe #23 wh=0, bt=1, DJ=0 misfires), [x] H2.13: Reducing `ceil_min_clear` (`1.50 -> 1.35m`) + tightening `arc_max_dist_m` (`5.0 -> 4.4m`) unlocks flat BJs under Orokin door arches without head-bonking — ✅ PASS (score: 9/10 | baked in dev_proto.rs, Probe #23 wh=0, AirRoll/BJ=80.7%), [x] H2.14: Re-anchoring `straight_run()` across `< 1.2m` micro-stubs (`bend <= 60°`) + `H2.13` (`ceil_min_clear=1.35, arc_max_dist_m=4.4`) cuts `Sprint (turn)` and `bj_clear` — ✅ PASS (score: 8/10 | ceil_low 157->0, bj_clear 438->236, AirRedirect=10), [x] H2.15: Cutting ground dead-time between BJs (`lintel ray 1.75->1.52m`, `grounded_ticks >= 1`, `GroundRoll Recovery 140->80ms`) lifts parkour cadence and cuts `ceil_low` — ✅ PASS (score: 9/10 | AirRoll/BJ=80.7–84.0%, Evac=31.2s, wh=0), [x] H2.1: Raising `AirRoll/BJ` ratio >= 70% cuts 10-15s across Capture + Evacuation — ❌ FAIL (score: 4/10 | AirRoll=6/35=17%, Evac=12.5 m/s) (+12 more)

### Community 4 - "WarframeX64Exe"
Cohesion: 0.00
Nodes (721): AccessibilityAvatarHighlight, ActionFigurePlaceableAreaTrigger, AdultOperatorCHelmetCinClosedClothSkeletalCloth, AdultOperatorCPonchoBackClothMaleSkeletalCloth, AdultOperatorCPonchoClothFemaleClothSkeletalCloth, AdultOperatorCPonchoDangleClothMaleSkeletalCloth, AdultOperatorCPonchoFrontClothFemaleSkeletalCloth, AdultOperatorCShoulderPadLClothFemaleSkeletalCloth (+713 more)

### Community 5 - "physx.rs"
Cohesion: 0.06
Nodes (64): actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), clearance_field_roundtrips_binary_and_points_gradient_toward_corridor_center(), ClearanceField, conj() (+56 more)

### Community 6 - "replay.rs"
Cohesion: 0.06
Nodes (77): BufWriter, TraceSample, aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_replay_dir(), append_only_writer_recovers_after_crash_truncation(), BatchReport (+69 more)

### Community 7 - "KeySequencer"
Cohesion: 0.05
Nodes (54): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix(), CameraBasis (+46 more)

### Community 8 - "engine.rs"
Cohesion: 0.10
Nodes (36): build_replay_records(), build_scene_dump(), collect_combat_candidates(), current_or_last_replay_id(), default_live_mpc_cfg(), HardwareState, kb_input(), KeyData (+28 more)

### Community 9 - "reader.rs"
Cohesion: 0.06
Nodes (81): resolve_goal(), AtomicBool, is_selected(), label(), Name, Object, project(), Rarity (+73 more)

### Community 10 - "cache.rs"
Cohesion: 0.08
Nodes (65): active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance(), build_world_surfaces(), cache_root(), CacheRuntimeStats (+57 more)

### Community 11 - "TasApp"
Cohesion: 0.09
Nodes (32): Cmd, collect_hud_screen_segments(), configure_overlay_window(), hotkey(), hud_layer_style(), HudLevelCache, HudSegment, LuaObj (+24 more)

### Community 12 - "replay_2d.rs"
Cohesion: 0.15
Nodes (25): apply_click_to_seek(), clearance_color(), click_to_seek_synchronizes_session(), compute_world_key(), deviation_color(), draw_2d_navmesh(), draw_2d_overlays(), draw_dashed_line() (+17 more)

### Community 13 - "scenarios/mod.rs"
Cohesion: 0.07
Nodes (39): Box, Capture, Instant, Object, Option, Self, Exterminate, Instant (+31 more)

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
Cohesion: 0.11
Nodes (45): build_tiles_stats(), execute_raycast(), BallisticProfileDto, CacheStatsDto, CameraArbiterDto, ClearanceTileStatusDto, CtrlRequest, default_layer() (+37 more)

### Community 20 - "contracts.rs"
Cohesion: 0.13
Nodes (17): default_capability_snapshot(), CapabilitySnapshot, CursorMode, FastPose, FrameKind, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments() (+9 more)

### Community 21 - "TasAction"
Cohesion: 0.10
Nodes (21): Default, TasConfig, generate(), Vec, generate(), Vec, allows_operator_profile(), detect_medium() (+13 more)

### Community 22 - "Nav"
Cohesion: 0.12
Nodes (13): cell(), in_exempt_passage(), inside(), LinkBox, Nav, Arc, HashMap, HashSet (+5 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.08
Nodes (83): add3(), append_aabb(), append_arc_probes(), append_ballistic_links(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles() (+75 more)

### Community 25 - "dev_api.rs"
Cohesion: 0.13
Nodes (34): apply_ctrl(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary(), build_world() (+26 more)

### Community 26 - "HpaGraph"
Cohesion: 0.07
Nodes (38): WorldTopology, AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaGraph (+30 more)

### Community 27 - "Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`)"
Cohesion: 0.20
Nodes (10): 1. Замысел и цель рефакторинга (Intent & Why), 2. Цели, не-цели и анти-цели (Goals, Non-Goals, Anti-Goals), 3. Жёсткие ограничения (Constraints), 4. Рассмотренные подходы и выбор (Approaches), 6. Что остаётся на усмотрение разработчика при реализации (Left to the Builder), 7. Порядок безопасного рефакторинга (Phased Execution Roadmap), Анти-цели (Anti-Goals — что считается провалом даже при «рабочем» коде), Архитектура «с нуля»: Dual-Scale Lock-Free Autopilot (`warframe-tools`) (+2 more)

### Community 28 - "level_render.rs"
Cohesion: 0.16
Nodes (25): analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point(), floor_band_and_picking_and_project_clip_segment_work_accurately(), kind_name(), navmesh_emits_only_boundary_contours_without_internal_diagonals(), pick_shape_2d(), pick_shape_2d_filtered() (+17 more)

### Community 30 - "ReplayApp"
Cohesion: 0.12
Nodes (24): apply_theme(), inspected_key(), main(), propagate_inspected_change(), propagate_inspected_change_syncs_bidirectionally_and_clears(), ReplayApp, App, Context (+16 more)

### Community 31 - "4. Route Stability & Corridor Integrity"
Cohesion: 0.17
Nodes (12): 4. Route Stability & Corridor Integrity, [~] H4.4: Penalizing elevator-shaft links (`+25m` virtual cost when non-elevator stair/drop path exists) avoids slow elevator rides — 🚧 BLOCKED (requires elevator-shaft `LinkBox` tag in `nav.rs`; `H1.3` already suppresses mid-shaft BJ/Jump), [x] H4.10: Widening `dyn_target_drift_m` (`5.0 -> 7.5m`) and `dyn_replan_ms` (`650 -> 900ms`) during fleeing Capture target chase stabilizes `Dynamic Route` — ✅ PASS (score: 8/10 | baked in dev_proto.rs, Probe #23 wh=0, bt=1), [x] H4.11: Pre-computing `Clearance Field` with RAM cache + parallel warm load + player-distance cold ordering (`H7.3/H7.6/H7.7`) removes nav-rebuild frame stalls — ✅ PASS (score: 9/10 | implemented in cache.rs, 96+53 tests green), [x] H4.1: Skipping unnecessary `Dynamic Route` `route_gen` resets in `walk.rs` cuts `route_refreshes` from 70 to `<= 20` — ✅ PASS (score: 9/10 | refreshes=19, no_route=0.0s, cam_accel=58.0), [x] H4.2: Eliminating `wall_clips=12..14` seen in `trace summary` via stricter PhysX capsule pruning (`corridor_sweep` stair lift `0.55m` + `guard_corridor_integrity` centering) — ✅ PASS (score: 8/10 | wall_clips 13->7, Probe #24 wh=0, Evac bt=0), [x] H4.3: Pushing funnel-smoothed corner waypoints along `Clearance Field` gradient stops doorframe shoulder clipping on 90° Void turns — ✅ PASS (score: 9/10 | center_waypoints active in nav.rs + guard_corridor_integrity, Probe #24 wh=0), [x] H4.5: Raising `static_off_corridor_m` (`7.5 -> 10.0m`) cuts mid-mission `route_rebuilds` and eliminates `ожидание маршрута` — ✅ PASS (score: 9/10 | Probe #23 no_route=0.0s, ожидание маршрута=0) (+4 more)

### Community 33 - "6. PhysX Geometry, BVH & Query Performance"
Cohesion: 0.10
Nodes (21): 6. PhysX Geometry, BVH & Query Performance, [~] H6.10: Parallelizing cold `Mesh::new(tris)` BVH builds across cores with `rayon` — 🚧 BLOCKED (requires empty-cache cold load harness; `H7.2`+`H7.3` RAM cache makes repeat loads `< 1ms`), [~] H6.11: Batching `NpActor` header read (`0x08..0xAC`) into one RPM in `read_actor()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.12: Caching known `T_STATIC` actor pointers from `StaticWatch` for `read_dynamic_near()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.13: Increasing `read_dynamic_near()` polling rate from `1 Hz` to `5–10 Hz` — 🚧 BLOCKED (depends on `H6.12`; `door_wait` already `0.2–1.0s` via `H1.4a`), [~] H6.14: Precomputing `inv_q` and `inv_scale` on `Shape` — 🚧 BLOCKED (requires `.wfscene` scaled-mesh micro-benchmark harness), [~] H6.16: Separating `Shape` world AABBs (`lo`, `hi`) into a contiguous SoA array — 🚧 BLOCKED (requires `.wfscene` 2000-shape micro-benchmark harness), [~] H6.19: Filtering out-of-bounds static PhysX shapes during `Geometry::from_shapes` — 🚧 BLOCKED (requires passing `TilePlacement` AABBs into `Geometry::read` pipeline) (+13 more)

### Community 34 - "abilities.rs"
Cohesion: 0.43
Nodes (3): DesyncCorrection, DesyncObserver, Option

### Community 35 - "plan_mpc"
Cohesion: 0.13
Nodes (25): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, interact_penalty(), is_near_combat(), mode_family(), plan_mpc() (+17 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "navmesh.rs"
Cohesion: 0.19
Nodes (31): all_five_maneuver_chains_selected_fastest_first_and_exposed_on_nav_path_snap_and_offmesh(), balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), components_stay_apart_without_a_link(), disconnected_vertical_shaft_remains_reachable_and_nav_build_is_fast(), free_drop_links_a_ledge_to_the_floor_below(), high_drop_is_one_way_down_and_nearest_prefers_same_floor(), level_links_connect_floors_and_doors() (+23 more)

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.18
Nodes (35): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), check(), exec_mission_step(), handle_replay_cmd(), http_call() (+27 more)

### Community 40 - "tas_core_tests.rs"
Cohesion: 0.19
Nodes (14): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_escapes_corner_starting_contact_without_aimglide_freeze() (+6 more)

### Community 41 - "LevelGeometry"
Cohesion: 0.25
Nodes (15): canon_edge_key(), cross(), dot(), FeatureEdge, HeightCell, LayerKind, LevelGeometry, mul() (+7 more)

### Community 42 - "DynamicObstacle"
Cohesion: 0.13
Nodes (21): air_field_does_not_thrash_near_local_goal(), commitment_duration_s(), commitment_holds_action_across_20hz_ticks_and_interrupts_on_medium_change(), CommitmentState, ControlDirective, distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), dynamics_signature() (+13 more)

### Community 43 - "5. Детальная архитектура системы («Как строим»)"
Cohesion: 0.20
Nodes (10): 5.1. Чистая структура монорепозитория и граф крейтов (`5 crates + 3 apps + tools/dumper`), 5.2. Четыре неблокирующих контура времени выполнения (Zero-Freeze Runtime), 5.3. Universal Mission Director, UI-модалки, Хабы и Взлом консолей, 5.4. Двухмасштабная навигация (`Indoor` vs `Open-World Landscape`) и `TabooMemory`, 5.5. Авто-модель способностей варфреймов и транспорта (`CapabilityModel`), 5.6. S-Curve Camera & Input Arbiter (`250 Гц`, `cam_accel <= 75 rad/s²`), 5. Детальная архитектура системы («Как строим»), Капсульный `EscapeSolver` + `3D TabooMemory` (гарантия 0 затупов) (+2 more)

### Community 44 - "ARCHITECTURE.md"
Cohesion: 0.22
Nodes (4): Considered Options, Hybrid World Model (Navigation Mesh + Two-Layer PhysX), Considered Options, Self-Contained Run Replays and Native `wf-replay` Viewer

### Community 45 - "Geometry"
Cohesion: 0.15
Nodes (24): bridge_point_reachable(), dynamic_edge_penalty(), find_nearby_drop_opening(), has_portal_los(), HeapItem, is_passable_void_mechanism(), locate_tas_floor(), MacroTarget (+16 more)

### Community 46 - "off_mesh.rs"
Cohesion: 0.16
Nodes (15): lateral_yaw_redirect_curves_around_pillar_blocking_straight_arc(), BallisticPlan, dxz(), OffMeshKind, OffMeshLink, ParkourManeuver, Option, Self (+7 more)

### Community 47 - ".locate"
Cohesion: 0.30
Nodes (11): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), d3(), path_goes_around_a_wall_instead_of_through_it(), path_in_an_open_room_is_straight(), portal_aware_floor_routing_avoids_oscillation_on_same_floor_exit_and_drops_for_lower_exit(), route() (+3 more)

### Community 48 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.16
Nodes (14): AbilityBuildParams, find_wormhole_target(), Default, Self, seg_aabb_hit(), norm2(), norm3(), Default (+6 more)

### Community 50 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 51 - "Map2DState"
Cohesion: 0.19
Nodes (8): ColorMode2D, level_geometry_caching_and_2d_picking(), Map2DState, Default, Self, Vec, dynamic_obstacles_fingerprint(), analyze_path_clearance()

### Community 52 - "Vec"
Cohesion: 0.15
Nodes (6): label_components(), NavSnap, Self, Vec, Tri, wfn2_roundtrip_preserves_ballistic_links_and_reads_legacy_wfn1()

### Community 53 - "String"
Cohesion: 0.19
Nodes (16): apply_tune_patch(), build_tune_map(), capture_screen_region(), execute_map(), execute_reload(), execute_screenshot(), parse_query(), BTreeMap (+8 more)

### Community 54 - "ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта"
Cohesion: 0.33
Nodes (5): 1. Контекст и цель, 2. Выбранное решение и аргументация, 3. Рассмотренные аналоги и сравнение, 4. Почему аналоги не выбраны и компромиссы (Trade-offs), ADR-0017: Чистый корневой Cargo Workspace (5 крейтов + 3 бинарника) и удаление балласта

### Community 56 - "7. Multi-Layer Cache, Persistence & Startup"
Cohesion: 0.10
Nodes (21): 7. Multi-Layer Cache, Persistence & Startup, [~] H7.11: Compressing `WFM1` (`meshes/*.bin`) and `WFC1` (`clearance/*.bin`) with `LZ4` (`lz4_flex`) shrinks disk footprint — 🚧 BLOCKED (requires adding external `lz4_flex` crate to `Cargo.toml`), [~] H7.13: Implementing true LRU eviction (updating file `mtime` on cache hit) — 🚧 BLOCKED (requires `filetime` crate or Win32 `SetFileTime` wrapper), [~] H7.14: Caching an in-memory `HashSet<String>` of existing cache keys per directory — 🚧 BLOCKED (requires cold-miss syscall bench; `H7.2`/`H7.3` RAM cache already serves warm hits with 0 syscalls), [~] H7.15: Offloading disk saves to a bounded background writer channel — 🚧 BLOCKED (requires shutdown flush hook in `main.rs`; `H7.9`/`H7.18` already made saves atomic), [~] H7.17: Storing `Mesh` in `WFM1` as indexed `(verts, tris)` — 🚧 BLOCKED (breaks existing `WFM1` disk cache corpus format; needs `WFM2` migration), [~] H7.19: Deriving `BUILD_TAG` dynamically from `Warframe.x64.exe` PE header — 🚧 BLOCKED (requires plumbing live PE timestamp before `cache_root()` init), [~] H7.1: Replacing `SHA-256` in `hash_hex16()` with `xxh3` / `blake3` — 🚧 BLOCKED (requires external crate + invalidates existing disk cache hashes) (+13 more)

### Community 57 - "1. Obstacle Clearance & Drop Recovery"
Cohesion: 0.17
Nodes (12): 1. Obstacle Clearance & Drop Recovery, [x] H1.1: Balcony-railing drop jump (`down && close_block/chest_wall`) + stuck `close_block` jump eliminates -7.5s/-24.8s traps on live Ukko — ❌ FAIL (score: 2/10 | 45.8s focus_lost, stuck=44.2s), [x] H1.1a: Unconditional stuck-escape (`Jump` at >=450ms + lateral sidestep/roll at >=900ms under low ceiling) eliminates non-dead-end snags without backtracking — ✅ PASS (score: 8/10 | stuck=0.0-2.1s, wh=0, bt=0, no_route=0.0s), [x] H1.2: Moving self-revive `[X]` outside `if dead_end` (trigger on `d3 < 0.15m` for `>= 2.8s`) recovers from open-room deaths in ~5s instead of hanging 42.8s — ❌ FAIL (score: 4/10 | 60.7s stuck_timeout during Capture [X] at 0.60m), [x] H1.2a: Holding `[X]` for 2.2s inside `interact_capture` after 7.5s stall recovers from deaths during Capture `[X]` — ❌ FAIL (score: 6/10 | revived via `[X]`, but died 6.2m away first and ran out of bleed timer), [x] H1.2b: Universal 4.5s immobile `[X]` self-revive in `ожидание маршрута` + 5.5s `interact_capture` fallback recovers from deaths anywhere in <= 8s — ✅ PASS (score: 8/10 | Capture [X]=10.3s, wh=0, bt=0, cam_accel=58.0), [x] H1.3: Suppressing `Bullet Jump` / `Jump` inside active `MovingPlatform` (Void elevator shafts) prevents mid-shaft ceiling snags (`-18.9s` capture/evac trap) — ✅ PASS (score: 8/10 | implemented in walk_core.rs, Probe #23 wh=0, bt=1), [x] H1.4: Lowering `door_wait_gap_m` (`2.3m -> 1.7m`) cuts `door_wait` from `3.6s` to `<= 1.5s` without door-leaf collisions — ✅ PASS (score: 9/10 | door_wait=0.7s, wh=0 on doors) (+4 more)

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

### Community 63 - "world_shims.rs"
Cohesion: 0.20
Nodes (13): blocks_view(), compute_for_test(), DummyRoute, foreground_pid(), game_focused(), key_name(), pressed_key(), HashSet (+5 more)

### Community 64 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 66 - "AgentState"
Cohesion: 0.24
Nodes (5): chasm_penalty(), AgentState, Default, Self, SpeedCalibrator

### Community 67 - "PhysxDll"
Cohesion: 0.15
Nodes (11): WarframeDumper.Schemas, ConvexMesh, HeightField, NpPhysics, NpRigidActor, NpScene, NpShape, PhysxDll (+3 more)

### Community 68 - "physx_dll.zig"
Cohesion: 0.15
Nodes (12): ConvexMesh, HeightField, NpPhysics, NpRigidActor, NpScene, NpShape, physx_dll, PxBase (+4 more)

### Community 70 - "Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)"
Cohesion: 0.14
Nodes (13): 10. Ukko gameplay time across consecutive layouts, 3. Capture Target Engagement & TTK, 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry, Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²), [ ] H9.2a: Adding head-height (`+1.65m`) ray to `best_open_dir()` prevents wedging deeper under sloped staircase overhangs (`tile=f1cc963b218b0971`) — ⏳ TODO, [x] H3.1: Closing to <= 16m before firing keeps `aiming <= 5.0s` — ❌ FAIL (score: 3/10 | Capture=94.5s, aiming=22.0s, melee=12.3s), [x] H3.1a: Capture fire range `<= 10.0m` + LMB suppression during `< 2.4m` melee `[E]` cuts Capture to `<= 35.0s` — ❌ FAIL (score: 5/10 | Capture=92.2s, aiming=11.5s, melee<3s), [x] H3.1b: Airborne Capture fire `<= 20.0m` + grounded `<= 12.0m` + moving melee `< 2.6m` cuts Capture (`цель + [X]`) to `<= 35.0s` — ✅ PASS (score: 9/10 | Цель=34.3s 12.1m/s, aiming=3.2s, wh=0, bt=0) (+5 more)

### Community 72 - "wf_proto"
Cohesion: 0.54
Nodes (8): wf-replay, wf_replay, warframe-tas, wf_autopilot, wf-dev, wf_mem, wf_proto, wf_spatial

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "WalkCounters"
Cohesion: 0.29
Nodes (5): LoadoutPolicyDto, Default, Self, TuneParams, WalkCounters

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 78 - "eelog.rs"
Cohesion: 0.18
Nodes (12): Clock, finish_since(), MissionOutcome, Arc, Instant, Option, RwLock, String (+4 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.25
Nodes (7): Combat & Loadout, Mission timing, Replay & Diagnostics, Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 81 - "offsets.zig"
Cohesion: 0.40
Nodes (4): offsets, physx_dll, warframe_dumper, warframe_x64_exe

### Community 82 - "offsets.cs"
Cohesion: 0.50
Nodes (3): WarframeDumper.Offsets, PhysxDll, WarframeX64Exe

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 89 - "11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)"
Cohesion: 0.07
Nodes (27): 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore), [ ] H11.19: Railing-hop `Jump` in `downed_stop` Capture `[X]` (`speed < 0.8 && (wait_s >= 1.2 || stop_dy > 1.0)`) + moving Melee `[E]` approach during `combat_target` (`stop_dist > 1.0`) — ⏳ IN_PROGRESS, [x] H11.10: Fix `ballistic_arc_check_with_dynamic` floor-clip (`y+0.34 -> y+0.48`), widen `straight_run` chord re-anchor (`2.0 -> 2.8m`), widen airborne-only corner pre-rotation (`5.0 -> 7.0m`), and add `50ms` `vy_ground` window — ⚠️ PARTIAL (score: 7/10 | Run #2 improved to 87.92s with Захват: эвакуация 55.9s wh=0 bt=0, Capture [X] 6.6-8.0s clean, but AirRoll/BJ still 54% because cam_forward 16m raycast crushed bj_clear on slight 12-18° angles, and Run #3 hit extraction_lost=44 outside 14m snap), [x] H11.11: Limit `cam_forward` launch clearance check to `4.5m` (clamp only if `!cam_ceil` or `< 3.6m`) + widen `exit_comp` snap to `30.0m` — ⚠️ PARTIAL (score: 7/10 | AirRoll/BJ jumped 54%->77.6%, ground dropped to 26% in #1, close_block 3.9s in #1, Run #2 89.5s gameplay with Захват: эвакуация bt=0, but Run #3 hit extraction_lost=59 with selected.len()==2), [x] H11.12: Smooth 36° doorway centering in `avoid_obstacles_3d` + `air_roll_after_ms = 145` + generalized `pcomp -> tcomp` 30m snap — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete with wh=0/0/0, Run #2 98.06s zero-incident wh=0 bt=0 stuck=0.2s, but air_roll_after_ms=145 dropped AirRoll/BJ 77.6%->60.9% and 7m pre-rotation raised unaligned=504), [x] H11.13: Rhythmic Speed-Slide (`260ms` Ctrl / `260ms` Sprint) on ground Sprint & turns + revert `air_roll_after_ms = 90` and airborne pre-rotation `5.0m` — ✅ PASS (score: 8/10 | 3/3 mission_complete, 87.59s on 1048m and 93.03s on 1163m with bt=1 stuck=0.2s, AirRoll/BJ=84.7% in #2, Capture [X] 6.6-6.9s, no_route=0.0s, wall_clips=4), [x] H11.14: Calibrate `cam_px_per_rad = 650.0` + flat-corridor `BJ -> AirRoll -> DJ` (`>= 14m`) + Speed-Slide from `4.2 m/s` — ❌ FAIL (score: 3/10 | cam_px_per_rad=650 overshot camera and flat DJ=23-26 hit lintels -> wh=5, AirRedirect=27-43, close_block=18.0s; Run #2 hit extraction_lost=33 on disconnected room > 30m from ecomp), [x] H11.15: Revert `H11.14` regressions + `router.rs` `frontier_goal` fallback for disconnected tiles + `cam_omega=26.5, cam_max_vel=13.8` (`<= 72 rad/s²`) + `280/180ms` Speed-Slide — ✅ PASS (reliability: 3/3 mission_complete, 0 extraction_lost, 0.0s no_route, AirRoll/BJ=80.4%, AirRedirect=6 in #1; gameplay 92.64s / 164.31s / 98.59s) (+19 more)

### Community 93 - "Clean-Sheet 3D TAS Core Architecture (`wf_tas_core` + `warframe-tas`)"
Cohesion: 0.09
Nodes (21): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Real-World Constraints, 4. Approaches Considered, 5.1 Workspace, Shared Prefactor & Release Packaging, 5.2 Layer 1 — Two-Level 3D Cost-to-Go & Exact PhysX Collision, 5.3 Layer 2 — Unified Multi-Mode Physics, EMA Calibrator & Hybrid Kinodynamic MPC, 5.4 Layer 3 (Milestone 2) — Persistent Per-`tile_hash` Kinodynamic Shortcut Cache (+13 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 102 - "8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)"
Cohesion: 0.17
Nodes (12): 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses), [x] H8.10: `avoid_obstacles` deflecting `steered_xz` while `look_pt` remains on raw route and `ahead()` aiming through corner walls into doorframes causes `close_block=4.3s` and repeated heading corrections — ✅ PASS (score: 9/10 | close_block 4.3s->0.1s, AirRedirect 11->1, wh=0), [x] H8.10a: Upgrading `H8.10` corner clamp to `corridor_sweep(player, goal, 0.42)` + suppressing `BJ` into closed `DoorLeaf < 5.5m` (`H1.4a`) eliminates Probe #20 doorframe/arch snags (`-10.4s`, `-9.9s`) — ✅ PASS (score: 9/10 | close_block 18.6->1.8s, door_wait 1.5->0.2s, wh=0), [x] H8.1: [PRIORITY] `is_dead_end()` casts `±60°` rays toward `out.goal` (`ahead` 7.6m around corners, through walls) instead of the immediate waypoint `route_pts[s+1]`, causing false `dead_end -> Backtrack (Обход 360°)` + bogus `avoid_zone` in valid doorways — ✅ PASS (score: 9/10 | Probe #18 bt=0, Probe #21 Evac bt=0 wh=0), [x] H8.2: [PRIORITY] `H5.3` airborne corner pre-rotation (`!inp.grounded && end_dxz < 4.5m -> look at pts[s+2]`) snaps `look_pt` BACK to segment `s` on the first grounded tick, causing back-and-forth camera whip (`cam_accel max=92.5 rad/s²`) and extra turns — ✅ PASS (score: 9/10 | cam_accel max 92.5->64.8, Sprint(turn) 288->41, unaligned 110->14), [x] H8.3: [PRIORITY] `LockedLeg::from_route` leaves `pts[0]` behind player when `corridor_sweep(player, pts[1], 0.36)` clips a doorframe, and `engine.reset_leg()` clears `min_tail = None`, pulling the bot backward on route refreshes (`route_refreshes=123`) — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0, 0 backward snaps), [x] H8.4: [PRIORITY] `no_route_since >= 900ms` (`route_broken`) and `no_progress` (`1300ms` instant `backtrack_after_ms` clamp) trigger premature `Backtrack` before lateral sidestep/jump escape finishes — ✅ PASS (score: 9/10 | Probe #23 bt=1, no_route=0.0s, stuck=0.1s), [x] H8.5: [PRIORITY] `nav.rs` `guard_corridor_integrity` falls back to raw zigzag navmesh centroids and `simplify_with_clearance` stops merging gentle bends, producing unnecessary micro-turns — ✅ PASS (score: 8/10 | AirRoll/BJ=80.7%, Evac=31.2s, wh=0, bt=1) (+4 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.08
Nodes (24): Exception, classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, capture(), find_warframe_pid() (+16 more)

### Community 118 - "Unified Feature-Edge Level Geometry Rendering and Visual Static Layer"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

### Community 119 - "5. Camera Arbiter, Input Timing & Phase Transitions"
Cohesion: 0.29
Nodes (7): 5. Camera Arbiter, Input Timing & Phase Transitions, [x] H5.1: Reducing `BJ` key-pulse hold overlap (`Ctrl` -> `Space` gap `20ms`) cuts `Старт BJ` ground delay — ✅ PASS (score: 9/10 | already 20ms in KeyPulseQueue::enqueue_bj, 0 misfires), [x] H5.2: Keeping `W + Shift` held continuously through `BJ` / `AirRoll` / `GroundRoll` pulses prevents mid-corridor micro-decelerations — ✅ PASS (score: 9/10 | verified in hold_with_pulses + unit test), [x] H5.3: Pre-rotating camera toward the *next* route segment when `< 4.5m` from a corner while airborne lands already aligned (`bj_reject: unaligned < 100`) — ✅ PASS (score: 9/10 | unaligned=50, Sprint(turn)=62, cam_accel=59.1), [x] H5.4: Shortening `aim` -> `nav` camera handoff grace (`350ms -> 180ms`) resumes parkour immediately after Capture target downs — ✅ PASS (score: 9/10 | Probe #23 Capture [X]=6.5s, wh=0, bt=0), [x] H5.5: Holding `[X]` (`120ms`) and arriving at `stop_dist <= 1.85m` (instead of `1.15m`) cuts `Захват: захватить [X]` from `8.0s` to `<= 7.0s` — ✅ PASS (score: 9/10 | 6.9s, wh=0, bt=0, st=0), [x] H5.6: `cam_px_per_rad=420.0` calibration against actual Warframe FOV/sensitivity keeps `cam_accel` bounded without overshoot — ✅ PASS (score: 9/10 | Probe #22/#24 cam_accel max=58.0 rad/s² <= 72)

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
- **1777 isolated node(s):** `MouseIn`, `KeyIn`, `MouseData`, `KeyData`, `ModuleEntry` (+1772 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **17 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `map_render.rs`, `plan_mpc`, `.nearest_in_clear`, `physx.rs`, `navmesh.rs`, `KeySequencer`, `reader.rs`, `DynamicObstacle`, `TasApp`, `replay_2d.rs`, `cache.rs`, `off_mesh.rs`, `TasWorldRef`, `Map2DState`, `Vec`, `Nav`, `replay_3d.rs`, `HpaGraph`?**
  _High betweenness centrality (0.032) - this node is a cross-community bridge._
- **Why does `WarframeX64Exe` connect `WarframeX64Exe` to `PhysxDll`?**
  _High betweenness centrality (0.030) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `map_render.rs`, `.nearest_in_clear`, `navmesh.rs`, `DynamicObstacle`, `TasApp`, `Geometry`, `off_mesh.rs`, `.locate`, `TasWorldRef`, `Vec`, `HpaGraph`, `level_render.rs`, `world_shims.rs`?**
  _High betweenness centrality (0.028) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `MouseData` to the rest of the system?**
  _1777 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `warframe_x64_exe.zig` be split into smaller, more focused modules?**
  _Cohesion score 0.0027624309392265192 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `2. Parkour Cadence & Corridor Speed` be split into smaller, more focused modules?**
  _Cohesion score 0.1 - nodes in this community are weakly interconnected._
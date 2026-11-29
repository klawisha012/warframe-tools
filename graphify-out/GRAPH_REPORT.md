# Graph Report - warframe-tools  (2026-11-30)

## Corpus Check
- 171 files · ~247,643 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2506 nodes · 6763 edges · 135 communities (114 shown, 21 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 136 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `b58ef8d8`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- vitals.rs
- router.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- 2. Parkour Cadence & Corridor Speed
- dev_proto.rs
- stats.py
- walk.rs
- navmesh.rs
- reader.rs
- Process
- Manager
- cache.rs
- level_render.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- combat_core.rs
- Rust overlay
- presets.rs
- replay_3d.rs
- route.rs
- replay.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- dev_api.rs
- .tick_inner
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- ExportTests
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- wf_sim.rs
- 4. Route Stability & Corridor Integrity
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- 6. PhysX Geometry, BVH & Query Performance
- mission_stats.py
- chk2.py
- nav_mesh_probe.py
- wf_nav/src/mpc.rs
- .locate
- 7. Multi-Layer Cache, Persistence & Startup
- 1. Obstacle Clearance & Drop Recovery
- warframe-overlay
- Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)
- Geometry
- Hybrid World Model (Navigation Mesh + Two-Layer PhysX)
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- recording.rs
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- String
- execute_input
- triage-labels.md
- Warframe Tools — Navigation & Movement
- Option
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- App
- theta_star.rs
- Domain Docs
- dxz
- Shared
- 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)
- SceneDump
- Angular Spring-Damper Camera Arbiter
- ReplaySession
- main.rs
- Self-Contained Run Replays and Native `wf-replay` Viewer
- 5. Дизайн по этапам
- Object
- Path
- walk_core.rs
- CameraArbiter
- rollout.rs
- ReplayApp
- 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- render_map_image_from_level
- ver2.py
- FakeProcess
- input_arbiter.rs
- Nav
- PhysicsModel
- replay_inspector.rs
- 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry
- String
- nav.rs
- token_overlay.py
- entity_dump.py
- describe
- Process
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- hf_record.rs
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- Capture
- DynamicObstacle
- ProcessDiscoveryTests
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- RecordMeta
- Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan
- Recorder
- HpaGraph
- flow_field.rs
- Ballistically Validated Takeoff Points Replacing Traversal Portals
- fit_parabola
- cs2_export.py
- shieldchk.py

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 107 edges
2. `Nav` - 104 edges
3. `Process` - 60 edges
4. `LevelGeometry` - 37 edges
5. `Shared` - 37 edges
6. `WalkEngine` - 34 edges
7. `room()` - 33 edges
8. `PhysicsModel` - 33 edges
9. `DynamicObstacle` - 33 edges
10. `DecisionFrame` - 30 edges

## Surprising Connections (you probably didn't know these)
- `eye_is_the_null_point_of_clip_x_y_w()` --calls--> `eye_from_matrix()`  [INFERRED]
  wf_tools/rust_overlay/src/dev_api/hf_record.rs → wf_tools/rust_overlay/src/reader.rs
- `depenetrate_passes_through_without_geometry()` --calls--> `depenetrate_if_touching()`  [INFERRED]
  wf_tools/rust_overlay/src/walk.rs → wf_tools/rust_overlay/src/walk_core.rs
- `array()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `extract_level()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `sample()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py

## Import Cycles
- None detected.

## Communities (135 total, 21 thin omitted)

### Community 0 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 1 - "router.rs"
Cohesion: 0.12
Nodes (46): background_physx_surface_upgrade_preserves_committed_prefix_underfoot(), bbox(), build(), build_directive(), build_with_lifecycle(), Cache, capture_approach(), capture_approach_needs_continuous_floor_and_body_clearance() (+38 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "2. Parkour Cadence & Corridor Speed"
Cohesion: 0.10
Nodes (20): 2. Parkour Cadence & Corridor Speed, [x] H2.10: Widening flat-corridor `align_thresh` (`0.80 -> 0.72` = 44°) when `bj_clear >= 10m` launches BJs 1-2 ticks sooner out of turns — ✅ PASS (score: 9/10 | unaligned 224->50, Sprint(turn) 373->62, AirRedirect=9), [x] H2.11: Executing `Landing Slide` (`Ctrl` tap) on fast `BJ -> AirRoll` landings (`drop > 2.2m || speed > 16 m/s`) — ❌ FAIL (skipped: adds 160ms Recovery dead-time vs `grounded_ticks >= 1` instant next BJ), [x] H2.12: Triggering `Double Jump` on vertical climbs (`climb_dy > 2.2m`) at `vel[1] <= 3.0` (instead of `1.5`) clears high Void balconies on attempt #1 — ✅ PASS (score: 8/10 | Probe #23 wh=0, bt=1, DJ=0 misfires), [x] H2.13: Reducing `ceil_min_clear` (`1.50 -> 1.35m`) + tightening `arc_max_dist_m` (`5.0 -> 4.4m`) unlocks flat BJs under Orokin door arches without head-bonking — ✅ PASS (score: 9/10 | baked in dev_proto.rs, Probe #23 wh=0, AirRoll/BJ=80.7%), [x] H2.14: Re-anchoring `straight_run()` across `< 1.2m` micro-stubs (`bend <= 60°`) + `H2.13` (`ceil_min_clear=1.35, arc_max_dist_m=4.4`) cuts `Sprint (turn)` and `bj_clear` — ✅ PASS (score: 8/10 | ceil_low 157->0, bj_clear 438->236, AirRedirect=10), [x] H2.15: Cutting ground dead-time between BJs (`lintel ray 1.75->1.52m`, `grounded_ticks >= 1`, `GroundRoll Recovery 140->80ms`) lifts parkour cadence and cuts `ceil_low` — ✅ PASS (score: 9/10 | AirRoll/BJ=80.7–84.0%, Evac=31.2s, wh=0), [x] H2.1: Raising `AirRoll/BJ` ratio >= 70% cuts 10-15s across Capture + Evacuation — ❌ FAIL (score: 4/10 | AirRoll=6/35=17%, Evac=12.5 m/s) (+12 more)

### Community 4 - "dev_proto.rs"
Cohesion: 0.06
Nodes (88): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), check(), exec_mission_step(), http_call(), launch_steps() (+80 more)

### Community 5 - "stats.py"
Cohesion: 0.53
Nodes (9): decode(), link(), main(), Read-only stats for Warframe SHA-256 dae1002...35aabdb. Example: python…, read(), require_vtable(), reserve_ammo(), snapshot() (+1 more)

### Community 6 - "walk.rs"
Cohesion: 0.08
Nodes (30): VecDeque, active_blocked_penalty(), active_blocked_positions(), active_blocked_zones(), avoid_penalty(), avoid_radius(), BlockedZone, clear_blocked_zones() (+22 more)

### Community 7 - "navmesh.rs"
Cohesion: 0.20
Nodes (28): balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), components_stay_apart_without_a_link(), free_drop_links_a_ledge_to_the_floor_below(), high_drop_is_one_way_down_and_nearest_prefers_same_floor(), level_links_connect_floors_and_doors(), lift(), optimize_path_centers_wall_hugging_corner_invariantly() (+20 more)

### Community 9 - "reader.rs"
Cohesion: 0.09
Nodes (62): AtomicBool, Drop, LinkKind, Name, all_types(), build_frame(), camera_axes(), Capture (+54 more)

### Community 10 - "Process"
Cohesion: 0.03
Nodes (7): dec(), rl(), main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 11 - "Manager"
Cohesion: 0.14
Nodes (18): Box, capture_normal_completion_routes_to_extraction(), capture_routes_to_target_then_switches_to_exterminate_on_enemy_zone(), Manager, manual_capture_also_switches_to_exterminate_when_target_vanishes_without_exit(), Mode, obj(), registry() (+10 more)

### Community 12 - "cache.rs"
Cohesion: 0.07
Nodes (70): mul_row_mat4(), String, TilePlacement, ClearanceField, HashMap, active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points() (+62 more)

### Community 13 - "level_render.rs"
Cohesion: 0.12
Nodes (44): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+36 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.09
Nodes (33): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+25 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "Corridor-First Routing Core — Design Spec"
Cohesion: 0.11
Nodes (18): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Constraints, 4. Approaches Considered, 5.1 Graph Layer (`nav.rs`), 5.2 Single-Truth Path Optimizer (`nav.rs` — Replaces 5 Competing Passes), 5.3 Route Lifecycle & Shared Ban Channel (`router.rs`, `cache.rs`), 5.4 Zero-Backtrack Execution (`walk_core.rs` + `walk.rs`) (+10 more)

### Community 18 - "combat_core.rs"
Cohesion: 0.06
Nodes (56): Aim, blocks_view(), foreground_pid(), game_focused(), key_name(), load_loadout(), loadout_path(), map_fire_action() (+48 more)

### Community 20 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 21 - "replay_3d.rs"
Cohesion: 0.08
Nodes (86): NativeBuffer, NativeProgram, NativeUniformLocation, NativeVertexArray, Response, ClearanceClass, Rect, add3() (+78 more)

### Community 22 - "route.rs"
Cohesion: 0.24
Nodes (11): collinear_points_are_visited_in_distance_order(), length(), path_len(), plan(), pts(), radar_basis(), radar_follows_camera_yaw(), Option (+3 more)

### Community 23 - "replay.rs"
Cohesion: 0.21
Nodes (18): CounterfactualRollout, dummy_scene(), dyn_obs_fingerprint(), dynamic_obstacles_fingerprint(), extract_events(), LoadedReplay, loads_legacy_wfscene_and_supports_2d_click_to_seek_and_events(), nearest_point_on_route() (+10 more)

### Community 25 - "dev_api.rs"
Cohesion: 0.10
Nodes (29): TcpStream, BitmapInfoHeader, box_tris(), build_route_response(), build_state(), build_state_returns_without_deadlock(), build_trace_summary(), crop_rect() (+21 more)

### Community 26 - ".tick_inner"
Cohesion: 0.09
Nodes (26): right_xz(), Default, TuneParams, adaptive_lookahead(), bj_reject_reason(), corridor_clearance(), corridor_clearance_profile(), cross_track_to_segment() (+18 more)

### Community 30 - "wf_sim.rs"
Cohesion: 0.18
Nodes (20): collect_scenes(), counterfactual_rollout_is_deterministic_and_aligns_with_replay_session(), decision_frame_candidates_and_phase_are_consistent_across_sim(), grid_room(), LoadedScene, main(), Option, PathBuf (+12 more)

### Community 31 - "4. Route Stability & Corridor Integrity"
Cohesion: 0.17
Nodes (12): 4. Route Stability & Corridor Integrity, [~] H4.4: Penalizing elevator-shaft links (`+25m` virtual cost when non-elevator stair/drop path exists) avoids slow elevator rides — 🚧 BLOCKED (requires elevator-shaft `LinkBox` tag in `nav.rs`; `H1.3` already suppresses mid-shaft BJ/Jump), [x] H4.10: Widening `dyn_target_drift_m` (`5.0 -> 7.5m`) and `dyn_replan_ms` (`650 -> 900ms`) during fleeing Capture target chase stabilizes `Dynamic Route` — ✅ PASS (score: 8/10 | baked in dev_proto.rs, Probe #23 wh=0, bt=1), [x] H4.11: Pre-computing `Clearance Field` with RAM cache + parallel warm load + player-distance cold ordering (`H7.3/H7.6/H7.7`) removes nav-rebuild frame stalls — ✅ PASS (score: 9/10 | implemented in cache.rs, 96+53 tests green), [x] H4.1: Skipping unnecessary `Dynamic Route` `route_gen` resets in `walk.rs` cuts `route_refreshes` from 70 to `<= 20` — ✅ PASS (score: 9/10 | refreshes=19, no_route=0.0s, cam_accel=58.0), [x] H4.2: Eliminating `wall_clips=12..14` seen in `trace summary` via stricter PhysX capsule pruning (`corridor_sweep` stair lift `0.55m` + `guard_corridor_integrity` centering) — ✅ PASS (score: 8/10 | wall_clips 13->7, Probe #24 wh=0, Evac bt=0), [x] H4.3: Pushing funnel-smoothed corner waypoints along `Clearance Field` gradient stops doorframe shoulder clipping on 90° Void turns — ✅ PASS (score: 9/10 | center_waypoints active in nav.rs + guard_corridor_integrity, Probe #24 wh=0), [x] H4.5: Raising `static_off_corridor_m` (`7.5 -> 10.0m`) cuts mid-mission `route_rebuilds` and eliminates `ожидание маршрута` — ✅ PASS (score: 9/10 | Probe #23 no_route=0.0s, ожидание маршрута=0) (+4 more)

### Community 33 - "6. PhysX Geometry, BVH & Query Performance"
Cohesion: 0.10
Nodes (21): 6. PhysX Geometry, BVH & Query Performance, [~] H6.10: Parallelizing cold `Mesh::new(tris)` BVH builds across cores with `rayon` — 🚧 BLOCKED (requires empty-cache cold load harness; `H7.2`+`H7.3` RAM cache makes repeat loads `< 1ms`), [~] H6.11: Batching `NpActor` header read (`0x08..0xAC`) into one RPM in `read_actor()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.12: Caching known `T_STATIC` actor pointers from `StaticWatch` for `read_dynamic_near()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.13: Increasing `read_dynamic_near()` polling rate from `1 Hz` to `5–10 Hz` — 🚧 BLOCKED (depends on `H6.12`; `door_wait` already `0.2–1.0s` via `H1.4a`), [~] H6.14: Precomputing `inv_q` and `inv_scale` on `Shape` — 🚧 BLOCKED (requires `.wfscene` scaled-mesh micro-benchmark harness), [~] H6.16: Separating `Shape` world AABBs (`lo`, `hi`) into a contiguous SoA array — 🚧 BLOCKED (requires `.wfscene` 2000-shape micro-benchmark harness), [~] H6.19: Filtering out-of-bounds static PhysX shapes during `Geometry::from_shapes` — 🚧 BLOCKED (requires passing `TilePlacement` AABBs into `Geometry::read` pipeline) (+13 more)

### Community 34 - "mission_stats.py"
Cohesion: 0.07
Nodes (28): Any, Process, classify_and_format_item(), diff_inventories(), EELogParser, extract_inventory_json_from_buffer(), find_warframe_pid(), InventorySnapshot (+20 more)

### Community 37 - "nav_mesh_probe.py"
Cohesion: 0.23
Nodes (11): array(), decode_polygons(), extract_level(), main(), Read candidate navigation polygons from the current game's LevelInfo objects.…, sample(), transform_point(), mesh_graph() (+3 more)

### Community 38 - "wf_nav/src/mpc.rs"
Cohesion: 0.14
Nodes (28): Condvar, background_mpc_worker_returns_fresh_plan_asynchronously(), candidate_actions(), combat_aim_glide_request_chains_aim_glide_in_flight(), geom_with_boxes(), has_side_wall(), low_ceiling_prunes_bullet_jump_and_picks_ground_roll_or_slide(), MpcAction (+20 more)

### Community 39 - ".locate"
Cohesion: 0.30
Nodes (11): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), d3(), path_goes_around_a_wall_instead_of_through_it(), path_in_an_open_room_is_straight(), portal_aware_floor_routing_avoids_oscillation_on_same_floor_exit_and_drops_for_lower_exit(), route() (+3 more)

### Community 56 - "7. Multi-Layer Cache, Persistence & Startup"
Cohesion: 0.10
Nodes (21): 7. Multi-Layer Cache, Persistence & Startup, [~] H7.11: Compressing `WFM1` (`meshes/*.bin`) and `WFC1` (`clearance/*.bin`) with `LZ4` (`lz4_flex`) shrinks disk footprint — 🚧 BLOCKED (requires adding external `lz4_flex` crate to `Cargo.toml`), [~] H7.13: Implementing true LRU eviction (updating file `mtime` on cache hit) — 🚧 BLOCKED (requires `filetime` crate or Win32 `SetFileTime` wrapper), [~] H7.14: Caching an in-memory `HashSet<String>` of existing cache keys per directory — 🚧 BLOCKED (requires cold-miss syscall bench; `H7.2`/`H7.3` RAM cache already serves warm hits with 0 syscalls), [~] H7.15: Offloading disk saves to a bounded background writer channel — 🚧 BLOCKED (requires shutdown flush hook in `main.rs`; `H7.9`/`H7.18` already made saves atomic), [~] H7.17: Storing `Mesh` in `WFM1` as indexed `(verts, tris)` — 🚧 BLOCKED (breaks existing `WFM1` disk cache corpus format; needs `WFM2` migration), [~] H7.19: Deriving `BUILD_TAG` dynamically from `Warframe.x64.exe` PE header — 🚧 BLOCKED (requires plumbing live PE timestamp before `cache_root()` init), [~] H7.1: Replacing `SHA-256` in `hash_hex16()` with `xxh3` / `blake3` — 🚧 BLOCKED (requires external crate + invalidates existing disk cache hashes) (+13 more)

### Community 57 - "1. Obstacle Clearance & Drop Recovery"
Cohesion: 0.17
Nodes (12): 1. Obstacle Clearance & Drop Recovery, [x] H1.1: Balcony-railing drop jump (`down && close_block/chest_wall`) + stuck `close_block` jump eliminates -7.5s/-24.8s traps on live Ukko — ❌ FAIL (score: 2/10 | 45.8s focus_lost, stuck=44.2s), [x] H1.1a: Unconditional stuck-escape (`Jump` at >=450ms + lateral sidestep/roll at >=900ms under low ceiling) eliminates non-dead-end snags without backtracking — ✅ PASS (score: 8/10 | stuck=0.0-2.1s, wh=0, bt=0, no_route=0.0s), [x] H1.2: Moving self-revive `[X]` outside `if dead_end` (trigger on `d3 < 0.15m` for `>= 2.8s`) recovers from open-room deaths in ~5s instead of hanging 42.8s — ❌ FAIL (score: 4/10 | 60.7s stuck_timeout during Capture [X] at 0.60m), [x] H1.2a: Holding `[X]` for 2.2s inside `interact_capture` after 7.5s stall recovers from deaths during Capture `[X]` — ❌ FAIL (score: 6/10 | revived via `[X]`, but died 6.2m away first and ran out of bleed timer), [x] H1.2b: Universal 4.5s immobile `[X]` self-revive in `ожидание маршрута` + 5.5s `interact_capture` fallback recovers from deaths anywhere in <= 8s — ✅ PASS (score: 8/10 | Capture [X]=10.3s, wh=0, bt=0, cam_accel=58.0), [x] H1.3: Suppressing `Bullet Jump` / `Jump` inside active `MovingPlatform` (Void elevator shafts) prevents mid-shaft ceiling snags (`-18.9s` capture/evac trap) — ✅ PASS (score: 8/10 | implemented in walk_core.rs, Probe #23 wh=0, bt=1), [x] H1.4: Lowering `door_wait_gap_m` (`2.3m -> 1.7m`) cuts `door_wait` from `3.6s` to `<= 1.5s` without door-leaf collisions — ✅ PASS (score: 9/10 | door_wait=0.7s, wh=0 on doors) (+4 more)

### Community 70 - "Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)"
Cohesion: 0.13
Nodes (14): 10. Ukko gameplay time across consecutive layouts, 3. Capture Target Engagement & TTK, 5. Camera Arbiter, Input Timing & Phase Transitions, Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²), [x] H3.1: Closing to <= 16m before firing keeps `aiming <= 5.0s` — ❌ FAIL (score: 3/10 | Capture=94.5s, aiming=22.0s, melee=12.3s), [x] H3.1a: Capture fire range `<= 10.0m` + LMB suppression during `< 2.4m` melee `[E]` cuts Capture to `<= 35.0s` — ❌ FAIL (score: 5/10 | Capture=92.2s, aiming=11.5s, melee<3s), [x] H3.1b: Airborne Capture fire `<= 20.0m` + grounded `<= 12.0m` + moving melee `< 2.6m` cuts Capture (`цель + [X]`) to `<= 35.0s` — ✅ PASS (score: 9/10 | Цель=34.3s 12.1m/s, aiming=3.2s, wh=0, bt=0), [x] H3.2: Suppressing unnecessary `Jump`/`BJ`/`Roll` around Capture Target (`capturing` within `4.5m` on same floor) + raising `[X]` interact arrive radius (`1.15 -> 1.85m`, `120ms` hold) eliminates jumping/orbiting around target — ✅ PASS (score: 10/10 | Цель=11.1s + [X]=6.9s = 18.0s, wh=0, bt=0, st=0) (+6 more)

### Community 71 - "Geometry"
Cohesion: 0.06
Nodes (63): FnOnce, actor_array(), actors(), add(), cell(), classify_dynamic_box(), clearance_field_roundtrips_binary_and_points_gradient_toward_corridor_center(), conj() (+55 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "recording.rs"
Cohesion: 0.17
Nodes (23): Analysis, analyze(), analyze_labels_bj_glide_cancel_and_air_roll_and_measures_speed(), calibrate_after_run(), Estimate, fit(), fit_recovers_sprint_bj_speed_and_gravity_from_model_generated_run(), FitReport (+15 more)

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - "String"
Cohesion: 0.19
Nodes (14): BufWriter, append_only_writer_recovers_after_crash_truncation(), format_utc_hms(), now_unix_ms(), ReplayWriter, Instant, Result, Self (+6 more)

### Community 78 - "execute_input"
Cohesion: 0.13
Nodes (17): File, Clock, finish_since(), MissionOutcome, Arc, Instant, Option, RwLock (+9 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.25
Nodes (7): Combat & Loadout, Mission timing, Replay & Diagnostics, Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 81 - "Option"
Cohesion: 0.16
Nodes (11): cell(), clear_balcony_climb(), clear_vertical(), inside(), label_components(), LinkBox, RawMesh, Arc (+3 more)

### Community 84 - "App"
Cohesion: 0.11
Nodes (24): CreationContext, Visuals, aim_tab(), App, category_selection_respects_rarity_and_unions_with_manual_selection(), configure_overlay_window(), hotkey(), HudLevelCache (+16 more)

### Community 85 - "theta_star.rs"
Cohesion: 0.21
Nodes (23): avoid_respawn_pit_zone_is_bypassed_cleanly(), check_los_two_stage(), clearance_field_fast_reject_triggers_before_bvh_sweep(), CoreOutcome, LazyThetaQuery, LazyThetaQuery<'a>, LazyThetaResult, off_mesh_window_link_with_traversal_portal_is_never_bypassed() (+15 more)

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 87 - "dxz"
Cohesion: 0.18
Nodes (15): CombatMovementHint, dxz(), nearest_forward_geom(), plan_three_tier(), Option, Vec, segment_geom(), segment_geom_high_bj_arc_never_jumps_back_to_leg_zero() (+7 more)

### Community 88 - "Shared"
Cohesion: 0.26
Nodes (19): apply_ctrl(), build_objects_response(), build_samples_response(), build_tiles_list(), build_world_response(), execute_dump(), execute_run(), handle_request() (+11 more)

### Community 89 - "11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)"
Cohesion: 0.08
Nodes (25): 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore), [ ] H11.19: Railing-hop `Jump` in `downed_stop` Capture `[X]` (`speed < 0.8 && (wait_s >= 1.2 || stop_dy > 1.0)`) + moving Melee `[E]` approach during `combat_target` (`stop_dist > 1.0`) — ⏳ IN_PROGRESS, [x] H11.10: Fix `ballistic_arc_check_with_dynamic` floor-clip (`y+0.34 -> y+0.48`), widen `straight_run` chord re-anchor (`2.0 -> 2.8m`), widen airborne-only corner pre-rotation (`5.0 -> 7.0m`), and add `50ms` `vy_ground` window — ⚠️ PARTIAL (score: 7/10 | Run #2 improved to 87.92s with Захват: эвакуация 55.9s wh=0 bt=0, Capture [X] 6.6-8.0s clean, but AirRoll/BJ still 54% because cam_forward 16m raycast crushed bj_clear on slight 12-18° angles, and Run #3 hit extraction_lost=44 outside 14m snap), [x] H11.11: Limit `cam_forward` launch clearance check to `4.5m` (clamp only if `!cam_ceil` or `< 3.6m`) + widen `exit_comp` snap to `30.0m` — ⚠️ PARTIAL (score: 7/10 | AirRoll/BJ jumped 54%->77.6%, ground dropped to 26% in #1, close_block 3.9s in #1, Run #2 89.5s gameplay with Захват: эвакуация bt=0, but Run #3 hit extraction_lost=59 with selected.len()==2), [x] H11.12: Smooth 36° doorway centering in `avoid_obstacles_3d` + `air_roll_after_ms = 145` + generalized `pcomp -> tcomp` 30m snap — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete with wh=0/0/0, Run #2 98.06s zero-incident wh=0 bt=0 stuck=0.2s, but air_roll_after_ms=145 dropped AirRoll/BJ 77.6%->60.9% and 7m pre-rotation raised unaligned=504), [x] H11.13: Rhythmic Speed-Slide (`260ms` Ctrl / `260ms` Sprint) on ground Sprint & turns + revert `air_roll_after_ms = 90` and airborne pre-rotation `5.0m` — ✅ PASS (score: 8/10 | 3/3 mission_complete, 87.59s on 1048m and 93.03s on 1163m with bt=1 stuck=0.2s, AirRoll/BJ=84.7% in #2, Capture [X] 6.6-6.9s, no_route=0.0s, wall_clips=4), [x] H11.14: Calibrate `cam_px_per_rad = 650.0` + flat-corridor `BJ -> AirRoll -> DJ` (`>= 14m`) + Speed-Slide from `4.2 m/s` — ❌ FAIL (score: 3/10 | cam_px_per_rad=650 overshot camera and flat DJ=23-26 hit lintels -> wh=5, AirRedirect=27-43, close_block=18.0s; Run #2 hit extraction_lost=33 on disconnected room > 30m from ecomp), [x] H11.15: Revert `H11.14` regressions + `router.rs` `frontier_goal` fallback for disconnected tiles + `cam_omega=26.5, cam_max_vel=13.8` (`<= 72 rad/s²`) + `280/180ms` Speed-Slide — ✅ PASS (reliability: 3/3 mission_complete, 0 extraction_lost, 0.0s no_route, AirRoll/BJ=80.4%, AirRedirect=6 in #1; gameplay 92.64s / 164.31s / 98.59s) (+17 more)

### Community 90 - "SceneDump"
Cohesion: 0.22
Nodes (13): TraceSample, binary_wfs2_scene_dump_roundtrips_visual_and_dynamic_primitives(), Fn, Option, Result, Self, String, Vec (+5 more)

### Community 93 - "main.rs"
Cohesion: 0.14
Nodes (22): Cmd, collect_hud_screen_segments(), height_color(), height_color_goes_from_green_at_bottom_to_red_at_top(), hud_dist_sq(), hud_layer_style(), hud_segments_clip_frustum_and_cap_nearest_segments(), hud_segments_filter_by_radius_and_layer_toggles_and_stay_non_black() (+14 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "Object"
Cohesion: 0.19
Nodes (15): Object, Exterminate, Instant, Option, Self, ActionHint, Directive, is_attack_marker() (+7 more)

### Community 97 - "Path"
Cohesion: 0.20
Nodes (7): Path, dir_size_bytes(), replays_root(), ReplayStore, RolloutEntry, Into, PathBuf

### Community 98 - "walk_core.rs"
Cohesion: 0.16
Nodes (30): aoe_standoff_steers_away_and_dead_vitals_triggers_immediate_revive(), camera_arbiter_has_no_ringing_under_real_game_transport_delay(), camera_arbiter_stays_silent_inside_deadzone_and_bounds_angular_acceleration(), camera_arbiter_step_tuned_handles_nan_inputs_without_panicking(), cross_track_axis_correction_steers_back_to_route(), crouch_slide_under_low_lintel_and_aim_glide_in_combat_and_wide_gap(), depenetrate_escapes_inside_l_corner_and_ramp_profile_keeps_bj_clear(), depenetrate_if_touching() (+22 more)

### Community 99 - "CameraArbiter"
Cohesion: 0.22
Nodes (5): angular_error_from_matrix(), camera_arbiter_blends_after_aim_handoff_and_grants_brief_critical_priority(), CameraArbiter, CameraStep, Default

### Community 100 - "rollout.rs"
Cohesion: 0.20
Nodes (26): check_optimization_gate(), count_route_wall_clips(), LegOutcome, LegParams, MissionLeg, nearest_recorded_tile(), normalize_route_jumps(), normalize_route_jumps_matches_segment_count() (+18 more)

### Community 101 - "ReplayApp"
Cohesion: 0.06
Nodes (55): InspectedKey, Receiver, Stroke, floor_band(), FloorBand, apply_theme(), clone_replay_for_rollout(), inspected_key() (+47 more)

### Community 102 - "8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)"
Cohesion: 0.17
Nodes (12): 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses), [x] H8.10: `avoid_obstacles` deflecting `steered_xz` while `look_pt` remains on raw route and `ahead()` aiming through corner walls into doorframes causes `close_block=4.3s` and repeated heading corrections — ✅ PASS (score: 9/10 | close_block 4.3s->0.1s, AirRedirect 11->1, wh=0), [x] H8.10a: Upgrading `H8.10` corner clamp to `corridor_sweep(player, goal, 0.42)` + suppressing `BJ` into closed `DoorLeaf < 5.5m` (`H1.4a`) eliminates Probe #20 doorframe/arch snags (`-10.4s`, `-9.9s`) — ✅ PASS (score: 9/10 | close_block 18.6->1.8s, door_wait 1.5->0.2s, wh=0), [x] H8.1: [PRIORITY] `is_dead_end()` casts `±60°` rays toward `out.goal` (`ahead` 7.6m around corners, through walls) instead of the immediate waypoint `route_pts[s+1]`, causing false `dead_end -> Backtrack (Обход 360°)` + bogus `avoid_zone` in valid doorways — ✅ PASS (score: 9/10 | Probe #18 bt=0, Probe #21 Evac bt=0 wh=0), [x] H8.2: [PRIORITY] `H5.3` airborne corner pre-rotation (`!inp.grounded && end_dxz < 4.5m -> look at pts[s+2]`) snaps `look_pt` BACK to segment `s` on the first grounded tick, causing back-and-forth camera whip (`cam_accel max=92.5 rad/s²`) and extra turns — ✅ PASS (score: 9/10 | cam_accel max 92.5->64.8, Sprint(turn) 288->41, unaligned 110->14), [x] H8.3: [PRIORITY] `LockedLeg::from_route` leaves `pts[0]` behind player when `corridor_sweep(player, pts[1], 0.36)` clips a doorframe, and `engine.reset_leg()` clears `min_tail = None`, pulling the bot backward on route refreshes (`route_refreshes=123`) — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0, 0 backward snaps), [x] H8.4: [PRIORITY] `no_route_since >= 900ms` (`route_broken`) and `no_progress` (`1300ms` instant `backtrack_after_ms` clamp) trigger premature `Backtrack` before lateral sidestep/jump escape finishes — ✅ PASS (score: 9/10 | Probe #23 bt=1, no_route=0.0s, stuck=0.1s), [x] H8.5: [PRIORITY] `nav.rs` `guard_corridor_integrity` falls back to raw zigzag navmesh centroids and `simplify_with_clearance` stops merging gentle bends, producing unnecessary micro-turns — ✅ PASS (score: 8/10 | AirRoll/BJ=80.7%, Evac=31.2s, wh=0, bt=1) (+4 more)

### Community 104 - "render_map_image_from_level"
Cohesion: 0.25
Nodes (17): RgbImage, blend_rgb(), clip_line(), draw_circle(), draw_disc(), draw_line(), draw_line_clipped(), edge_style() (+9 more)

### Community 107 - "input_arbiter.rs"
Cohesion: 0.08
Nodes (54): Value, best_runway(), focused(), hold(), player(), Option, Result, RwLock (+46 more)

### Community 108 - "Nav"
Cohesion: 0.08
Nodes (11): in_exempt_passage(), Nav, NavSnap, HashMap, HashSet, Self, Vec, segment_distance_sq() (+3 more)

### Community 109 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 110 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (20): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+12 more)

### Community 111 - "9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry"
Cohesion: 0.33
Nodes (6): 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry, [ ] H9.2a: Adding head-height (`+1.65m`) ray to `best_open_dir()` prevents wedging deeper under sloped staircase overhangs (`tile=f1cc963b218b0971`) — ⏳ TODO, [x] H9.1: Widening `straight_run()` gentle-bend tolerance (`cos >= 0.766` = 40°, stub re-anchor `< 2.0m`) cuts `Sprint (turn)` (`506 -> <= 260`) — ✅ PASS (score: 9/10 | Sprint(turn) 506->184, unaligned 346->128, wh=0), [x] H9.2: Upgrading `best_open_dir()` (knee-height `+0.35m` ray, `bias * 1.5`, camera turn in `bt.escape`) eliminates `attempt=8..35` repeat backtrack loops — ❌ FAIL (score: 4/10 | Probe #27 #2/2 still hit attempt=20 under sloped staircase overhang on tile f1cc963b218b0971), [x] H9.3: Filtering teleport/cutscene speed spikes (`> 45 m/s`) in `wf-dev` trace summary/report restores accurate `avg_speed` / `max_speed` telemetry — ✅ PASS (score: 10/10 | max_speed 25355->37.2 m/s, realistic avg_speed 9.0 m/s), [x] H9.4: Excluding extraction cutscene (`extracting && stop_dist < 6.0m && spd < 0.8`) from `close_block`/`slow` time-loss accounting removes the fake `-10.2s [close_block]` hole on Liset dock — ✅ PASS (score: 10/10 | -10.2s Liset hole gone in Probe #27 Run #1)

### Community 112 - "String"
Cohesion: 0.21
Nodes (17): capture_dir(), capture_screen_rect(), do_raycast(), encode_jpeg(), execute_reload(), json_err(), json_ok(), prune_capture_dir() (+9 more)

### Community 113 - "nav.rs"
Cohesion: 0.40
Nodes (3): OffMeshKind, OffMeshLink, Option

### Community 114 - "token_overlay.py"
Cohesion: 0.21
Nodes (14): main(), Read-only data feed for the Rust overlay. One JSON frame per line on stdout., InteractiveFilterTest, obj(), count_types(), game_window(), is_interactive(), main() (+6 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.30
Nodes (16): Exception, capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword(), Read the current Warframe RegionMgr object registry without modifying the… (+8 more)

### Community 116 - "describe"
Cohesion: 0.29
Nodes (7): describe(), main(), Human-readable descriptions of runtime classes, with conservative fallbacks.…, Return (label, kind, basis); only exact descriptions lack the ≈ mark., snapshot_mapping(), visible_label(), EntityNamesTest

### Community 117 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 118 - "Unified Feature-Edge Level Geometry Rendering and Visual Static Layer"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Unified Feature-Edge Level Geometry Rendering and Visual Static Layer

### Community 119 - "hf_record.rs"
Cohesion: 0.17
Nodes (13): eye_is_the_null_point_of_clip_x_y_w(), Arc, Instant, Option, PathBuf, RwLock, Vec, Session (+5 more)

### Community 120 - "Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)"
Cohesion: 0.20
Nodes (9): 1. Единые слои без дублирования, 2. Наглядный `Маршрут vs След` и отклонение, 3. Русский интерфейс, тёмная тема и Инспектор, Архитектура изменений, Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты), Зачем это нужно, Проверка готовности, Рассмотренные подходы (+1 more)

### Community 122 - "Capture"
Cohesion: 0.25
Nodes (4): Capture, Instant, Option, Self

### Community 123 - "DynamicObstacle"
Cohesion: 0.13
Nodes (24): capsule_hits_dyn(), Capsule, DynamicObstacle, DynamicShape, ArcProbe, ballistic_arc_check(), ballistic_arc_check_with_dynamic(), ballistic_arc_probe() (+16 more)

### Community 125 - "Детали изменений (`walk_core.rs` + `dev_proto.rs`)"
Cohesion: 0.20
Nodes (9): 1. Честная геометрия прямой в `straight_run()`, 2. Удержание оси маршрута (Cross-Track / Stanley-коррекция + умный `lookahead`), 3. Жёсткие и понятные ворота `Maneuver Planner`, 4. Проверка и валидация, Детали изменений (`walk_core.rs` + `dev_proto.rs`), Дизайн: Точное следование `Route` и пересмотр `Maneuver Planner` (Вариант A), Проблема (по данным реальных прогонов), Рассмотренные подходы (+1 more)

### Community 126 - "RecordMeta"
Cohesion: 0.35
Nodes (11): app_root(), list(), load(), profile_path(), recordings_root(), RecordMeta, PathBuf, Result (+3 more)

### Community 127 - "Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan"
Cohesion: 0.50
Nodes (3): Consequences, Considered Options, Route-Bound Full-Flight Ballistic Arc Checks with Yaw×Pitch Fan

### Community 128 - "Recorder"
Cohesion: 0.36
Nodes (9): build_report(), flush_tile_visit(), push_event(), Recorder, Default, Instant, Sample, stop_trace() (+1 more)

### Community 129 - "HpaGraph"
Cohesion: 0.12
Nodes (22): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaGraph, HpaPortal (+14 more)

### Community 130 - "flow_field.rs"
Cohesion: 0.07
Nodes (52): exact_centered_corridor_clear(), exact_standing_corridor_clear(), fast_segment_precheck(), Option, sample_clearance(), segment_dist_sq(), map_action(), read_vec3() (+44 more)

### Community 131 - "Ballistically Validated Takeoff Points Replacing Traversal Portals"
Cohesion: 0.50
Nodes (3): Ballistically Validated Takeoff Points Replacing Traversal Portals, Consequences, Considered Options

### Community 132 - "fit_parabola"
Cohesion: 0.50
Nodes (4): fit_parabola(), resolve(), Iterator, Option

### Community 133 - "cs2_export.py"
Cohesion: 0.38
Nodes (5): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…

## Knowledge Gaps
- **257 isolated node(s):** `warframe-overlay`, `wf_nav`, `WfNavStatus`, `WfNavActionId`, `LazyThetaQuery<'a>` (+252 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **21 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `router.rs`, `flow_field.rs`, `navmesh.rs`, `reader.rs`, `cache.rs`, `level_render.rs`, `combat_core.rs`, `replay_3d.rs`, `.tick_inner`, `wf_sim.rs`, `wf_nav/src/mpc.rs`, `Option`, `App`, `theta_star.rs`, `dxz`, `walk_core.rs`, `rollout.rs`, `ReplayApp`, `Nav`, `hf_record.rs`, `DynamicObstacle`?**
  _High betweenness centrality (0.100) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `HpaGraph`, `flow_field.rs`, `router.rs`, `rollout.rs`, `walk_core.rs`, `wf_nav/src/mpc.rs`, `navmesh.rs`, `.locate`, `Option`, `combat_core.rs`, `App`, `theta_star.rs`, `dxz`, `.tick_inner`, `DynamicObstacle`, `wf_sim.rs`?**
  _High betweenness centrality (0.092) - this node is a cross-community bridge._
- **Why does `Path` connect `Path` to `router.rs`, `flow_field.rs`, `dev_proto.rs`, `SceneDump`, `navmesh.rs`, `.locate`, `recording.rs`, `Nav`, `String`, `String`, `replay.rs`, `theta_star.rs`, `dxz`, `dev_api.rs`, `RecordMeta`, `wf_sim.rs`?**
  _High betweenness centrality (0.067) - this node is a cross-community bridge._
- **What connects `warframe-overlay`, `wf_nav`, `WfNavStatus` to the rest of the system?**
  _257 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `router.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.11843137254901961 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `2. Parkour Cadence & Corridor Speed` be split into smaller, more focused modules?**
  _Cohesion score 0.1 - nodes in this community are weakly interconnected._
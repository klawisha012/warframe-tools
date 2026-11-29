# Graph Report - warframe-tools  (2026-11-29)

## Corpus Check
- 169 files · ~237,806 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2431 nodes · 6452 edges · 129 communities (109 shown, 20 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 126 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `c5f37161`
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
- mod.rs
- cache.rs
- wf_dev.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- combat_core.rs
- Rust overlay
- presets.rs
- replay_3d.rs
- route.rs
- level_render.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- dev_api.rs
- wf_sim.rs
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- ExportTests
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- rollout.rs
- 4. Route Stability & Corridor Integrity
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- 6. PhysX Geometry, BVH & Query Performance
- mission_stats.py
- chk2.py
- nav_mesh_probe.py
- wf_nav/src/mpc.rs
- .tick_inner
- 7. Multi-Layer Cache, Persistence & Startup
- 1. Obstacle Clearance & Drop Recovery
- warframe-overlay
- Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)
- physx.rs
- Hybrid World Model (Navigation Mesh + Two-Layer PhysX)
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- recording.rs
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- .locate
- cinematics.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- String
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- App
- theta_star.rs
- Domain Docs
- lib.rs
- Shared
- 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)
- Angular Spring-Damper Camera Arbiter
- 5. Camera Arbiter, Input Timing & Phase Transitions
- render_map_image_from_level
- Self-Contained Run Replays and Native `wf-replay` Viewer
- 5. Дизайн по этапам
- ReplayApp
- Object
- walk_core.rs
- CameraArbiter
- Path
- String
- 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)
- Sim-First Mission Optimization via Mission Benchmark Rollouts
- SceneDump
- ver2.py
- shieldchk.py
- input_arbiter.rs
- Nav
- main.rs
- replay_inspector.rs
- cs2_export.py
- DecisionFrame
- token_overlay.py
- entity_dump.py
- describe
- Process
- Unified Feature-Edge Level Geometry Rendering and Visual Static Layer
- ver.py
- Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)
- execute_input
- ProcessDiscoveryTests
- Детали изменений (`walk_core.rs` + `dev_proto.rs`)
- Geometry
- DynamicObstacle
- nav.rs
- HpaGraph
- flow_field.rs
- LoadoutPolicyDto

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 103 edges
2. `Nav` - 102 edges
3. `Process` - 60 edges
4. `Shared` - 37 edges
5. `WalkEngine` - 34 edges
6. `room()` - 32 edges
7. `PhysicsModel` - 31 edges
8. `LevelGeometry` - 30 edges
9. `DynamicObstacle` - 30 edges
10. `handle_request()` - 28 edges

## Surprising Connections (you probably didn't know these)
- `eye_is_the_null_point_of_clip_x_y_w()` --calls--> `eye_from_matrix()`  [INFERRED]
  wf_tools/rust_overlay/src/dev_api/hf_record.rs → wf_tools/rust_overlay/src/reader.rs
- `array()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `extract_level()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `sample()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `main()` --uses--> `ReadError`  [INFERRED]
  scripts/overlay_feed.py → scripts/dumper/entity_dump.py

## Import Cycles
- None detected.

## Communities (129 total, 20 thin omitted)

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
Cohesion: 0.10
Nodes (51): BallisticProfileDto, CacheStatsDto, CameraArbiterDto, ClearanceTileStatusDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse (+43 more)

### Community 5 - "stats.py"
Cohesion: 0.53
Nodes (9): decode(), link(), main(), Read-only stats for Warframe SHA-256 dae1002...35aabdb. Example: python…, read(), require_vtable(), reserve_ammo(), snapshot() (+1 more)

### Community 6 - "walk.rs"
Cohesion: 0.07
Nodes (36): VecDeque, dxz(), active_blocked_penalty(), active_blocked_positions(), active_blocked_zones(), at_the_edge_the_drop_is_taken_and_aims_past_the_edge(), avoid_penalty(), avoid_radius() (+28 more)

### Community 7 - "navmesh.rs"
Cohesion: 0.20
Nodes (26): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), components_stay_apart_without_a_link(), high_drop_is_one_way_down_and_nearest_prefers_same_floor(), lift(), optimize_path_centers_wall_hugging_corner_invariantly(), optimize_path_collapses_gentle_arc_into_straight_line() (+18 more)

### Community 9 - "reader.rs"
Cohesion: 0.09
Nodes (65): AtomicBool, Drop, LinkKind, Iterator, Name, all_types(), blocks_movement(), build_frame() (+57 more)

### Community 10 - "Process"
Cohesion: 0.03
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 11 - "mod.rs"
Cohesion: 0.14
Nodes (22): Box, ActionHint, capture_normal_completion_routes_to_extraction(), capture_routes_to_target_then_switches_to_exterminate_on_enemy_zone(), Directive, is_capture_downed_marker(), Manager, manual_capture_also_switches_to_exterminate_when_target_vanishes_without_exit() (+14 more)

### Community 12 - "cache.rs"
Cohesion: 0.07
Nodes (69): make_tile(), mul_row_mat4(), String, TilePlacement, active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot (+61 more)

### Community 13 - "wf_dev.rs"
Cohesion: 0.18
Nodes (35): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), check(), exec_mission_step(), http_call(), launch_steps() (+27 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "Corridor-First Routing Core — Design Spec"
Cohesion: 0.11
Nodes (18): 1. Intent & Why, 2. Goals, Non-Goals, and Anti-Goals, 3. Constraints, 4. Approaches Considered, 5.1 Graph Layer (`nav.rs`), 5.2 Single-Truth Path Optimizer (`nav.rs` — Replaces 5 Competing Passes), 5.3 Route Lifecycle & Shared Ban Channel (`router.rs`, `cache.rs`), 5.4 Zero-Backtrack Execution (`walk_core.rs` + `walk.rs`) (+10 more)

### Community 18 - "combat_core.rs"
Cohesion: 0.06
Nodes (57): Aim, blocks_view(), foreground_pid(), game_focused(), key_name(), latest_movement_hint(), load_loadout(), loadout_path() (+49 more)

### Community 20 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 21 - "replay_3d.rs"
Cohesion: 0.10
Nodes (59): NativeBuffer, NativeProgram, NativeUniformLocation, NativeVertexArray, Response, Rect, add3(), append_aabb() (+51 more)

### Community 22 - "route.rs"
Cohesion: 0.24
Nodes (11): collinear_points_are_visited_in_distance_order(), length(), path_len(), plan(), pts(), radar_basis(), radar_follows_camera_yaw(), Option (+3 more)

### Community 23 - "level_render.rs"
Cohesion: 0.06
Nodes (71): Stroke, analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), ClearanceClass, cross(), dot() (+63 more)

### Community 25 - "dev_api.rs"
Cohesion: 0.10
Nodes (33): TcpStream, BitmapInfoHeader, box_tris(), build_report(), build_state_returns_without_deadlock(), crop_rect(), flush_tile_visit(), map_encodes_multi_floor_walls_with_distinct_tint_and_brightness() (+25 more)

### Community 26 - "wf_sim.rs"
Cohesion: 0.18
Nodes (20): collect_scenes(), counterfactual_rollout_is_deterministic_and_aligns_with_replay_session(), decision_frame_candidates_and_phase_are_consistent_across_sim(), grid_room(), LoadedScene, main(), Option, PathBuf (+12 more)

### Community 30 - "rollout.rs"
Cohesion: 0.22
Nodes (23): CounterfactualRollout, check_optimization_gate(), count_route_wall_clips(), LegOutcome, LegParams, MissionLeg, nearest_recorded_tile(), polyline_length_m() (+15 more)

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
Nodes (27): Condvar, background_mpc_worker_returns_fresh_plan_asynchronously(), candidate_actions(), combat_aim_glide_request_chains_aim_glide_in_flight(), geom_with_boxes(), has_side_wall(), low_ceiling_prunes_bullet_jump_and_picks_ground_roll_or_slide(), MpcAction (+19 more)

### Community 39 - ".tick_inner"
Cohesion: 0.08
Nodes (32): right_xz(), TuneParams, adaptive_lookahead(), angular_error_from_matrix(), ArcProbe, bj_reject_reason(), corridor_clearance(), corridor_clearance_profile() (+24 more)

### Community 56 - "7. Multi-Layer Cache, Persistence & Startup"
Cohesion: 0.10
Nodes (21): 7. Multi-Layer Cache, Persistence & Startup, [~] H7.11: Compressing `WFM1` (`meshes/*.bin`) and `WFC1` (`clearance/*.bin`) with `LZ4` (`lz4_flex`) shrinks disk footprint — 🚧 BLOCKED (requires adding external `lz4_flex` crate to `Cargo.toml`), [~] H7.13: Implementing true LRU eviction (updating file `mtime` on cache hit) — 🚧 BLOCKED (requires `filetime` crate or Win32 `SetFileTime` wrapper), [~] H7.14: Caching an in-memory `HashSet<String>` of existing cache keys per directory — 🚧 BLOCKED (requires cold-miss syscall bench; `H7.2`/`H7.3` RAM cache already serves warm hits with 0 syscalls), [~] H7.15: Offloading disk saves to a bounded background writer channel — 🚧 BLOCKED (requires shutdown flush hook in `main.rs`; `H7.9`/`H7.18` already made saves atomic), [~] H7.17: Storing `Mesh` in `WFM1` as indexed `(verts, tris)` — 🚧 BLOCKED (breaks existing `WFM1` disk cache corpus format; needs `WFM2` migration), [~] H7.19: Deriving `BUILD_TAG` dynamically from `Warframe.x64.exe` PE header — 🚧 BLOCKED (requires plumbing live PE timestamp before `cache_root()` init), [~] H7.1: Replacing `SHA-256` in `hash_hex16()` with `xxh3` / `blake3` — 🚧 BLOCKED (requires external crate + invalidates existing disk cache hashes) (+13 more)

### Community 57 - "1. Obstacle Clearance & Drop Recovery"
Cohesion: 0.17
Nodes (12): 1. Obstacle Clearance & Drop Recovery, [x] H1.1: Balcony-railing drop jump (`down && close_block/chest_wall`) + stuck `close_block` jump eliminates -7.5s/-24.8s traps on live Ukko — ❌ FAIL (score: 2/10 | 45.8s focus_lost, stuck=44.2s), [x] H1.1a: Unconditional stuck-escape (`Jump` at >=450ms + lateral sidestep/roll at >=900ms under low ceiling) eliminates non-dead-end snags without backtracking — ✅ PASS (score: 8/10 | stuck=0.0-2.1s, wh=0, bt=0, no_route=0.0s), [x] H1.2: Moving self-revive `[X]` outside `if dead_end` (trigger on `d3 < 0.15m` for `>= 2.8s`) recovers from open-room deaths in ~5s instead of hanging 42.8s — ❌ FAIL (score: 4/10 | 60.7s stuck_timeout during Capture [X] at 0.60m), [x] H1.2a: Holding `[X]` for 2.2s inside `interact_capture` after 7.5s stall recovers from deaths during Capture `[X]` — ❌ FAIL (score: 6/10 | revived via `[X]`, but died 6.2m away first and ran out of bleed timer), [x] H1.2b: Universal 4.5s immobile `[X]` self-revive in `ожидание маршрута` + 5.5s `interact_capture` fallback recovers from deaths anywhere in <= 8s — ✅ PASS (score: 8/10 | Capture [X]=10.3s, wh=0, bt=0, cam_accel=58.0), [x] H1.3: Suppressing `Bullet Jump` / `Jump` inside active `MovingPlatform` (Void elevator shafts) prevents mid-shaft ceiling snags (`-18.9s` capture/evac trap) — ✅ PASS (score: 8/10 | implemented in walk_core.rs, Probe #23 wh=0, bt=1), [x] H1.4: Lowering `door_wait_gap_m` (`2.3m -> 1.7m`) cuts `door_wait` from `3.6s` to `<= 1.5s` without door-leaf collisions — ✅ PASS (score: 9/10 | door_wait=0.7s, wh=0 on doors) (+4 more)

### Community 70 - "Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)"
Cohesion: 0.14
Nodes (13): 10. Ukko gameplay time across consecutive layouts, 3. Capture Target Engagement & TTK, 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry, Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²), [ ] H9.2a: Adding head-height (`+1.65m`) ray to `best_open_dir()` prevents wedging deeper under sloped staircase overhangs (`tile=f1cc963b218b0971`) — ⏳ TODO, [x] H3.1: Closing to <= 16m before firing keeps `aiming <= 5.0s` — ❌ FAIL (score: 3/10 | Capture=94.5s, aiming=22.0s, melee=12.3s), [x] H3.1a: Capture fire range `<= 10.0m` + LMB suppression during `< 2.4m` melee `[E]` cuts Capture to `<= 35.0s` — ❌ FAIL (score: 5/10 | Capture=92.2s, aiming=11.5s, melee<3s), [x] H3.1b: Airborne Capture fire `<= 20.0m` + grounded `<= 12.0m` + moving melee `< 2.6m` cuts Capture (`цель + [X]`) to `<= 35.0s` — ✅ PASS (score: 9/10 | Цель=34.3s 12.1m/s, aiming=3.2s, wh=0, bt=0) (+5 more)

### Community 71 - "physx.rs"
Cohesion: 0.06
Nodes (63): FnOnce, actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box(), clearance_field_roundtrips_binary_and_points_gradient_toward_corridor_center() (+55 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "recording.rs"
Cohesion: 0.06
Nodes (61): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+53 more)

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - ".locate"
Cohesion: 0.28
Nodes (13): clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), corridor_first_optimizer_handles_l_turn_s_corridor_doorframe_and_u_turn_with_zero_clips(), d3(), free_drop_links_a_ledge_to_the_floor_below(), level_links_connect_floors_and_doors(), path_goes_around_a_wall_instead_of_through_it(), path_in_an_open_room_is_straight(), portal_aware_floor_routing_avoids_oscillation_on_same_floor_exit_and_drops_for_lower_exit() (+5 more)

### Community 78 - "cinematics.rs"
Cohesion: 0.21
Nodes (9): File, Clock, finish_since(), MissionOutcome, Instant, Option, String, Scene (+1 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.25
Nodes (7): Combat & Loadout, Mission timing, Replay & Diagnostics, Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 81 - "String"
Cohesion: 0.21
Nodes (17): capture_dir(), capture_screen_rect(), do_raycast(), encode_jpeg(), execute_reload(), json_err(), json_ok(), prune_capture_dir() (+9 more)

### Community 84 - "App"
Cohesion: 0.14
Nodes (19): CreationContext, Visuals, aim_tab(), App, hotkey(), HudLevelCache, is_selected(), label() (+11 more)

### Community 85 - "theta_star.rs"
Cohesion: 0.21
Nodes (23): avoid_respawn_pit_zone_is_bypassed_cleanly(), check_los_two_stage(), clearance_field_fast_reject_triggers_before_bvh_sweep(), CoreOutcome, LazyThetaQuery, LazyThetaQuery<'a>, LazyThetaResult, off_mesh_window_link_with_traversal_portal_is_never_bypassed() (+15 more)

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 87 - "lib.rs"
Cohesion: 0.27
Nodes (10): CombatMovementHint, nearest_forward_geom(), plan_three_tier(), Option, Vec, segment_geom(), segment_geom_high_bj_arc_never_jumps_back_to_leg_zero(), tail_lengths() (+2 more)

### Community 88 - "Shared"
Cohesion: 0.20
Nodes (24): apply_ctrl(), build_objects_response(), build_route_response(), build_samples_response(), build_state(), build_tiles_list(), build_trace_summary(), build_world_response() (+16 more)

### Community 89 - "11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)"
Cohesion: 0.08
Nodes (24): 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore), [ ] H11.19: Railing-hop `Jump` in `downed_stop` Capture `[X]` (`speed < 0.8 && (wait_s >= 1.2 || stop_dy > 1.0)`) + moving Melee `[E]` approach during `combat_target` (`stop_dist > 1.0`) — ⏳ IN_PROGRESS, [x] H11.10: Fix `ballistic_arc_check_with_dynamic` floor-clip (`y+0.34 -> y+0.48`), widen `straight_run` chord re-anchor (`2.0 -> 2.8m`), widen airborne-only corner pre-rotation (`5.0 -> 7.0m`), and add `50ms` `vy_ground` window — ⚠️ PARTIAL (score: 7/10 | Run #2 improved to 87.92s with Захват: эвакуация 55.9s wh=0 bt=0, Capture [X] 6.6-8.0s clean, but AirRoll/BJ still 54% because cam_forward 16m raycast crushed bj_clear on slight 12-18° angles, and Run #3 hit extraction_lost=44 outside 14m snap), [x] H11.11: Limit `cam_forward` launch clearance check to `4.5m` (clamp only if `!cam_ceil` or `< 3.6m`) + widen `exit_comp` snap to `30.0m` — ⚠️ PARTIAL (score: 7/10 | AirRoll/BJ jumped 54%->77.6%, ground dropped to 26% in #1, close_block 3.9s in #1, Run #2 89.5s gameplay with Захват: эвакуация bt=0, but Run #3 hit extraction_lost=59 with selected.len()==2), [x] H11.12: Smooth 36° doorway centering in `avoid_obstacles_3d` + `air_roll_after_ms = 145` + generalized `pcomp -> tcomp` 30m snap — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete with wh=0/0/0, Run #2 98.06s zero-incident wh=0 bt=0 stuck=0.2s, but air_roll_after_ms=145 dropped AirRoll/BJ 77.6%->60.9% and 7m pre-rotation raised unaligned=504), [x] H11.13: Rhythmic Speed-Slide (`260ms` Ctrl / `260ms` Sprint) on ground Sprint & turns + revert `air_roll_after_ms = 90` and airborne pre-rotation `5.0m` — ✅ PASS (score: 8/10 | 3/3 mission_complete, 87.59s on 1048m and 93.03s on 1163m with bt=1 stuck=0.2s, AirRoll/BJ=84.7% in #2, Capture [X] 6.6-6.9s, no_route=0.0s, wall_clips=4), [x] H11.14: Calibrate `cam_px_per_rad = 650.0` + flat-corridor `BJ -> AirRoll -> DJ` (`>= 14m`) + Speed-Slide from `4.2 m/s` — ❌ FAIL (score: 3/10 | cam_px_per_rad=650 overshot camera and flat DJ=23-26 hit lintels -> wh=5, AirRedirect=27-43, close_block=18.0s; Run #2 hit extraction_lost=33 on disconnected room > 30m from ecomp), [x] H11.15: Revert `H11.14` regressions + `router.rs` `frontier_goal` fallback for disconnected tiles + `cam_omega=26.5, cam_max_vel=13.8` (`<= 72 rad/s²`) + `280/180ms` Speed-Slide — ✅ PASS (reliability: 3/3 mission_complete, 0 extraction_lost, 0.0s no_route, AirRoll/BJ=80.4%, AirRedirect=6 in #1; gameplay 92.64s / 164.31s / 98.59s) (+16 more)

### Community 92 - "5. Camera Arbiter, Input Timing & Phase Transitions"
Cohesion: 0.29
Nodes (7): 5. Camera Arbiter, Input Timing & Phase Transitions, [x] H5.1: Reducing `BJ` key-pulse hold overlap (`Ctrl` -> `Space` gap `20ms`) cuts `Старт BJ` ground delay — ✅ PASS (score: 9/10 | already 20ms in KeyPulseQueue::enqueue_bj, 0 misfires), [x] H5.2: Keeping `W + Shift` held continuously through `BJ` / `AirRoll` / `GroundRoll` pulses prevents mid-corridor micro-decelerations — ✅ PASS (score: 9/10 | verified in hold_with_pulses + unit test), [x] H5.3: Pre-rotating camera toward the *next* route segment when `< 4.5m` from a corner while airborne lands already aligned (`bj_reject: unaligned < 100`) — ✅ PASS (score: 9/10 | unaligned=50, Sprint(turn)=62, cam_accel=59.1), [x] H5.4: Shortening `aim` -> `nav` camera handoff grace (`350ms -> 180ms`) resumes parkour immediately after Capture target downs — ✅ PASS (score: 9/10 | Probe #23 Capture [X]=6.5s, wh=0, bt=0), [x] H5.5: Holding `[X]` (`120ms`) and arriving at `stop_dist <= 1.85m` (instead of `1.15m`) cuts `Захват: захватить [X]` from `8.0s` to `<= 7.0s` — ✅ PASS (score: 9/10 | 6.9s, wh=0, bt=0, st=0), [x] H5.6: `cam_px_per_rad=420.0` calibration against actual Warframe FOV/sensitivity keeps `cam_accel` bounded without overshoot — ✅ PASS (score: 9/10 | Probe #22/#24 cam_accel max=58.0 rad/s² <= 72)

### Community 93 - "render_map_image_from_level"
Cohesion: 0.22
Nodes (20): RgbImage, floor_band(), FloorBand, blend_rgb(), clip_line(), draw_circle(), draw_disc(), draw_line() (+12 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "ReplayApp"
Cohesion: 0.18
Nodes (13): Receiver, apply_theme(), main(), ReplayApp, Context, Instant, Option, PathBuf (+5 more)

### Community 97 - "Object"
Cohesion: 0.13
Nodes (15): Object, Capture, Instant, Option, Self, Exterminate, Instant, Option (+7 more)

### Community 98 - "walk_core.rs"
Cohesion: 0.17
Nodes (27): aoe_standoff_steers_away_and_dead_vitals_triggers_immediate_revive(), camera_arbiter_has_no_ringing_under_real_game_transport_delay(), camera_arbiter_stays_silent_inside_deadzone_and_bounds_angular_acceleration(), cross_track_axis_correction_steers_back_to_route(), crouch_slide_under_low_lintel_and_aim_glide_in_combat_and_wide_gap(), depenetrate_escapes_inside_l_corner_and_ramp_profile_keeps_bj_clear(), dynamic_ray_dist(), finalize_candidates() (+19 more)

### Community 99 - "CameraArbiter"
Cohesion: 0.24
Nodes (4): camera_arbiter_blends_after_aim_handoff_and_grants_brief_critical_priority(), CameraArbiter, CameraStep, Default

### Community 100 - "Path"
Cohesion: 0.14
Nodes (24): Path, dir_size_bytes(), dummy_scene(), extract_events(), format_utc_hms(), LoadedReplay, loads_legacy_wfscene_and_supports_2d_click_to_seek_and_events(), nearest_point_on_route() (+16 more)

### Community 101 - "String"
Cohesion: 0.25
Nodes (11): BufWriter, append_only_writer_recovers_after_crash_truncation(), dyn_obs_fingerprint(), ReplayMeta, ReplayWriter, Instant, Result, String (+3 more)

### Community 102 - "8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)"
Cohesion: 0.17
Nodes (12): 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses), [x] H8.10: `avoid_obstacles` deflecting `steered_xz` while `look_pt` remains on raw route and `ahead()` aiming through corner walls into doorframes causes `close_block=4.3s` and repeated heading corrections — ✅ PASS (score: 9/10 | close_block 4.3s->0.1s, AirRedirect 11->1, wh=0), [x] H8.10a: Upgrading `H8.10` corner clamp to `corridor_sweep(player, goal, 0.42)` + suppressing `BJ` into closed `DoorLeaf < 5.5m` (`H1.4a`) eliminates Probe #20 doorframe/arch snags (`-10.4s`, `-9.9s`) — ✅ PASS (score: 9/10 | close_block 18.6->1.8s, door_wait 1.5->0.2s, wh=0), [x] H8.1: [PRIORITY] `is_dead_end()` casts `±60°` rays toward `out.goal` (`ahead` 7.6m around corners, through walls) instead of the immediate waypoint `route_pts[s+1]`, causing false `dead_end -> Backtrack (Обход 360°)` + bogus `avoid_zone` in valid doorways — ✅ PASS (score: 9/10 | Probe #18 bt=0, Probe #21 Evac bt=0 wh=0), [x] H8.2: [PRIORITY] `H5.3` airborne corner pre-rotation (`!inp.grounded && end_dxz < 4.5m -> look at pts[s+2]`) snaps `look_pt` BACK to segment `s` on the first grounded tick, causing back-and-forth camera whip (`cam_accel max=92.5 rad/s²`) and extra turns — ✅ PASS (score: 9/10 | cam_accel max 92.5->64.8, Sprint(turn) 288->41, unaligned 110->14), [x] H8.3: [PRIORITY] `LockedLeg::from_route` leaves `pts[0]` behind player when `corridor_sweep(player, pts[1], 0.36)` clips a doorframe, and `engine.reset_leg()` clears `min_tail = None`, pulling the bot backward on route refreshes (`route_refreshes=123`) — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0, 0 backward snaps), [x] H8.4: [PRIORITY] `no_route_since >= 900ms` (`route_broken`) and `no_progress` (`1300ms` instant `backtrack_after_ms` clamp) trigger premature `Backtrack` before lateral sidestep/jump escape finishes — ✅ PASS (score: 9/10 | Probe #23 bt=1, no_route=0.0s, stuck=0.1s), [x] H8.5: [PRIORITY] `nav.rs` `guard_corridor_integrity` falls back to raw zigzag navmesh centroids and `simplify_with_clearance` stops merging gentle bends, producing unnecessary micro-turns — ✅ PASS (score: 8/10 | AirRoll/BJ=80.7%, Evac=31.2s, wh=0, bt=1) (+4 more)

### Community 104 - "SceneDump"
Cohesion: 0.22
Nodes (13): TraceSample, binary_wfs2_scene_dump_roundtrips_visual_and_dynamic_primitives(), Fn, Option, Result, Self, String, Vec (+5 more)

### Community 107 - "input_arbiter.rs"
Cohesion: 0.08
Nodes (54): Value, best_runway(), focused(), hold(), player(), Option, Result, RwLock (+46 more)

### Community 108 - "Nav"
Cohesion: 0.08
Nodes (9): cell(), inside(), Nav, NavSnap, HashMap, HashSet, Self, Vec (+1 more)

### Community 109 - "main.rs"
Cohesion: 0.10
Nodes (28): category_selection_respects_rarity_and_unions_with_manual_selection(), Cmd, collect_hud_screen_segments(), configure_overlay_window(), height_color(), height_color_goes_from_green_at_bottom_to_red_at_top(), hud_dist_sq(), hud_layer_style() (+20 more)

### Community 110 - "replay_inspector.rs"
Cohesion: 0.24
Nodes (15): action_color(), card_frame(), draw_inspector(), draw_key_pills(), draw_pill(), draw_timeline(), event_color(), format_keys() (+7 more)

### Community 111 - "cs2_export.py"
Cohesion: 0.38
Nodes (5): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…

### Community 113 - "DecisionFrame"
Cohesion: 0.29
Nodes (4): DecisionFrame, recover_unfinalized_meta(), ReplaySession, Option

### Community 114 - "token_overlay.py"
Cohesion: 0.20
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

### Community 120 - "Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты)"
Cohesion: 0.20
Nodes (9): 1. Единые слои без дублирования, 2. Наглядный `Маршрут vs След` и отклонение, 3. Русский интерфейс, тёмная тема и Инспектор, Архитектура изменений, Дизайн: Редизайн `wf-replay` (русский интерфейс, единые слои, 3D-ленты), Зачем это нужно, Проверка готовности, Рассмотренные подходы (+1 more)

### Community 122 - "execute_input"
Cohesion: 0.29
Nodes (8): Arc, RwLock, start(), execute_input(), key_to_scancode(), send_mouse_btn(), send_scan(), send_unicode_char()

### Community 125 - "Детали изменений (`walk_core.rs` + `dev_proto.rs`)"
Cohesion: 0.20
Nodes (9): 1. Честная геометрия прямой в `straight_run()`, 2. Удержание оси маршрута (Cross-Track / Stanley-коррекция + умный `lookahead`), 3. Жёсткие и понятные ворота `Maneuver Planner`, 4. Проверка и валидация, Детали изменений (`walk_core.rs` + `dev_proto.rs`), Дизайн: Точное следование `Route` и пересмотр `Maneuver Planner` (Вариант A), Проблема (по данным реальных прогонов), Рассмотренные подходы (+1 more)

### Community 126 - "Geometry"
Cohesion: 0.16
Nodes (15): probe_floor_y(), clear_balcony_climb(), clear_vertical(), in_exempt_passage(), label_components(), LinkBox, Arc, Option (+7 more)

### Community 127 - "DynamicObstacle"
Cohesion: 0.39
Nodes (9): capsule_hits_dyn(), Capsule, DynamicObstacle, ballistic_arc_check(), ballistic_arc_check_with_dynamic(), ballistic_arc_probe(), capsule_hits_dynamic(), capsule_hits_dynamic_ex() (+1 more)

### Community 128 - "nav.rs"
Cohesion: 0.40
Nodes (3): OffMeshKind, OffMeshLink, Option

### Community 129 - "HpaGraph"
Cohesion: 0.13
Nodes (21): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaGraph, HpaPortal (+13 more)

### Community 130 - "flow_field.rs"
Cohesion: 0.07
Nodes (52): exact_centered_corridor_clear(), exact_standing_corridor_clear(), fast_segment_precheck(), Option, sample_clearance(), segment_dist_sq(), map_action(), read_vec3() (+44 more)

### Community 148 - "LoadoutPolicyDto"
Cohesion: 0.33
Nodes (3): LoadoutPolicyDto, Default, Self

## Knowledge Gaps
- **252 isolated node(s):** `warframe-overlay`, `wf_nav`, `WfNavStatus`, `WfNavActionId`, `LazyThetaQuery<'a>` (+247 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `router.rs`, `flow_field.rs`, `navmesh.rs`, `reader.rs`, `cache.rs`, `combat_core.rs`, `level_render.rs`, `wf_sim.rs`, `rollout.rs`, `wf_nav/src/mpc.rs`, `.tick_inner`, `physx.rs`, `recording.rs`, `App`, `theta_star.rs`, `lib.rs`, `walk_core.rs`, `Nav`, `DynamicObstacle`?**
  _High betweenness centrality (0.099) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `HpaGraph`, `flow_field.rs`, `router.rs`, `walk_core.rs`, `wf_nav/src/mpc.rs`, `navmesh.rs`, `.tick_inner`, `.locate`, `combat_core.rs`, `App`, `theta_star.rs`, `rollout.rs`, `lib.rs`, `wf_sim.rs`, `Geometry`?**
  _High betweenness centrality (0.097) - this node is a cross-community bridge._
- **Why does `Path` connect `Path` to `router.rs`, `flow_field.rs`, `String`, `navmesh.rs`, `SceneDump`, `recording.rs`, `Nav`, `.locate`, `wf_dev.rs`, `String`, `theta_star.rs`, `lib.rs`, `dev_api.rs`, `wf_sim.rs`, `Geometry`?**
  _High betweenness centrality (0.068) - this node is a cross-community bridge._
- **What connects `warframe-overlay`, `wf_nav`, `WfNavStatus` to the rest of the system?**
  _252 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `router.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.11843137254901961 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `2. Parkour Cadence & Corridor Speed` be split into smaller, more focused modules?**
  _Cohesion score 0.1 - nodes in this community are weakly interconnected._
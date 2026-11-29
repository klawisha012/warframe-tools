# Graph Report - warframe-tools  (2026-11-29)

## Corpus Check
- 157 files · ~201,093 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2027 nodes · 5118 edges · 128 communities (108 shown, 20 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 104 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `c6c63688`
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
- theta_star.rs
- reader.rs
- Process
- Manager
- cache.rs
- Object
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- Corridor-First Routing Core — Design Spec
- combat_core.rs
- Rust overlay
- presets.rs
- WalkEngine
- route.rs
- main.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- scripts/wfmem.py
- nav_mesh_probe.py
- Modular Navigation DLL (`wf_nav`) with HPA*, Lazy Theta*, and Local Flow Fields
- ExportTests
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- String
- 4. Route Stability & Corridor Integrity
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- 6. PhysX Geometry, BVH & Query Performance
- mission_stats.py
- chk2.py
- token_overlay.py
- wf_nav/src/mpc.rs
- .update
- 7. Multi-Layer Cache, Persistence & Startup
- 1. Obstacle Clearance & Drop Recovery
- warframe-overlay
- Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)
- V
- Hybrid World Model (Navigation Mesh + Two-Layer PhysX)
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- recording.rs
- Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core
- Nav
- cinematics.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- entity_dump.py
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- ver.py
- describe
- Domain Docs
- walk_core.rs
- CameraArbiter
- 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)
- dev_api.rs
- Angular Spring-Damper Camera Arbiter
- 5. Camera Arbiter, Input Timing & Phase Transitions
- Path
- Shared
- 5. Дизайн по этапам
- dxz
- Process
- FakeProcess
- Capture
- cs2_export.py
- 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)
- 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry
- Geometry
- ver2.py
- shieldchk.py
- input_arbiter.rs
- ProcessDiscoveryTests
- WalkCounters
- execute_input
- HpaGraph
- flow_field.rs

## God Nodes (most connected - your core abstractions)
1. `Nav` - 94 edges
2. `Geometry` - 91 edges
3. `Process` - 60 edges
4. `Shared` - 37 edges
5. `room()` - 32 edges
6. `handle_request()` - 28 edges
7. `Object` - 28 edges
8. `WalkEngine` - 28 edges
9. `WorldClearance` - 26 edges
10. `Process` - 26 edges

## Surprising Connections (you probably didn't know these)
- `depenetrate_passes_through_without_geometry()` --calls--> `depenetrate_if_touching()`  [INFERRED]
  wf_tools/rust_overlay/src/walk.rs → wf_tools/rust_overlay/src/walk_core.rs
- `array()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `extract_level()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `sample()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `extract_level()` --calls--> `qword()`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py

## Import Cycles
- None detected.

## Communities (128 total, 20 thin omitted)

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
Nodes (51): build_trace_summary(), do_raycast(), execute_reload(), NetMetrics, BallisticProfileDto, CacheStatsDto, CameraArbiterDto, ClearanceTileStatusDto (+43 more)

### Community 5 - "stats.py"
Cohesion: 0.53
Nodes (9): decode(), link(), main(), Read-only stats for Warframe SHA-256 dae1002...35aabdb. Example: python…, read(), require_vtable(), reserve_ammo(), snapshot() (+1 more)

### Community 6 - "walk.rs"
Cohesion: 0.08
Nodes (32): VecDeque, active_blocked_penalty(), active_blocked_positions(), active_blocked_zones(), at_the_edge_the_drop_is_taken_and_aims_past_the_edge(), avoid_penalty(), avoid_radius(), BlockedZone (+24 more)

### Community 7 - "theta_star.rs"
Cohesion: 0.21
Nodes (23): avoid_respawn_pit_zone_is_bypassed_cleanly(), check_los_two_stage(), clearance_field_fast_reject_triggers_before_bvh_sweep(), CoreOutcome, LazyThetaQuery, LazyThetaQuery<'a>, LazyThetaResult, off_mesh_window_link_with_traversal_portal_is_never_bypassed() (+15 more)

### Community 9 - "reader.rs"
Cohesion: 0.10
Nodes (56): AtomicBool, Drop, LinkKind, Iterator, Name, all_types(), build_frame(), Capture (+48 more)

### Community 11 - "Manager"
Cohesion: 0.13
Nodes (18): Box, capture_normal_completion_routes_to_extraction(), capture_routes_to_target_then_switches_to_exterminate_on_enemy_zone(), Manager, manual_capture_also_switches_to_exterminate_when_target_vanishes_without_exit(), Mode, obj(), registry() (+10 more)

### Community 12 - "cache.rs"
Cohesion: 0.07
Nodes (68): mul_row_mat4(), String, TilePlacement, active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance() (+60 more)

### Community 13 - "Object"
Cohesion: 0.19
Nodes (15): Object, Exterminate, Instant, Option, Self, ActionHint, Directive, is_attack_marker() (+7 more)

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

### Community 21 - "WalkEngine"
Cohesion: 0.10
Nodes (14): Default, TuneParams, angular_error_from_matrix(), corridor_clearance(), corridor_clearance_profile(), ManeuverPhase, nearest_forward(), quant_key() (+6 more)

### Community 22 - "route.rs"
Cohesion: 0.24
Nodes (11): collinear_points_are_visited_in_distance_order(), length(), path_len(), plan(), pts(), radar_basis(), radar_follows_camera_yaw(), Option (+3 more)

### Community 23 - "main.rs"
Cohesion: 0.11
Nodes (23): Color32, Pos2, Visuals, App, Cmd, height_color(), height_color_goes_from_green_at_bottom_to_red_at_top(), is_selected() (+15 more)

### Community 25 - "scripts/wfmem.py"
Cohesion: 0.20
Nodes (4): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 26 - "nav_mesh_probe.py"
Cohesion: 0.23
Nodes (11): array(), decode_polygons(), extract_level(), main(), Read candidate navigation polygons from the current game's LevelInfo objects.…, sample(), transform_point(), mesh_graph() (+3 more)

### Community 30 - "String"
Cohesion: 0.14
Nodes (21): Into, T, TcpStream, flush_tile_visit(), json_err(), json_ok(), key_to_scancode(), parse_query() (+13 more)

### Community 31 - "4. Route Stability & Corridor Integrity"
Cohesion: 0.17
Nodes (12): 4. Route Stability & Corridor Integrity, [~] H4.4: Penalizing elevator-shaft links (`+25m` virtual cost when non-elevator stair/drop path exists) avoids slow elevator rides — 🚧 BLOCKED (requires elevator-shaft `LinkBox` tag in `nav.rs`; `H1.3` already suppresses mid-shaft BJ/Jump), [x] H4.10: Widening `dyn_target_drift_m` (`5.0 -> 7.5m`) and `dyn_replan_ms` (`650 -> 900ms`) during fleeing Capture target chase stabilizes `Dynamic Route` — ✅ PASS (score: 8/10 | baked in dev_proto.rs, Probe #23 wh=0, bt=1), [x] H4.11: Pre-computing `Clearance Field` with RAM cache + parallel warm load + player-distance cold ordering (`H7.3/H7.6/H7.7`) removes nav-rebuild frame stalls — ✅ PASS (score: 9/10 | implemented in cache.rs, 96+53 tests green), [x] H4.1: Skipping unnecessary `Dynamic Route` `route_gen` resets in `walk.rs` cuts `route_refreshes` from 70 to `<= 20` — ✅ PASS (score: 9/10 | refreshes=19, no_route=0.0s, cam_accel=58.0), [x] H4.2: Eliminating `wall_clips=12..14` seen in `trace summary` via stricter PhysX capsule pruning (`corridor_sweep` stair lift `0.55m` + `guard_corridor_integrity` centering) — ✅ PASS (score: 8/10 | wall_clips 13->7, Probe #24 wh=0, Evac bt=0), [x] H4.3: Pushing funnel-smoothed corner waypoints along `Clearance Field` gradient stops doorframe shoulder clipping on 90° Void turns — ✅ PASS (score: 9/10 | center_waypoints active in nav.rs + guard_corridor_integrity, Probe #24 wh=0), [x] H4.5: Raising `static_off_corridor_m` (`7.5 -> 10.0m`) cuts mid-mission `route_rebuilds` and eliminates `ожидание маршрута` — ✅ PASS (score: 9/10 | Probe #23 no_route=0.0s, ожидание маршрута=0) (+4 more)

### Community 33 - "6. PhysX Geometry, BVH & Query Performance"
Cohesion: 0.10
Nodes (21): 6. PhysX Geometry, BVH & Query Performance, [~] H6.10: Parallelizing cold `Mesh::new(tris)` BVH builds across cores with `rayon` — 🚧 BLOCKED (requires empty-cache cold load harness; `H7.2`+`H7.3` RAM cache makes repeat loads `< 1ms`), [~] H6.11: Batching `NpActor` header read (`0x08..0xAC`) into one RPM in `read_actor()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.12: Caching known `T_STATIC` actor pointers from `StaticWatch` for `read_dynamic_near()` — 🚧 BLOCKED (requires live RPM counter harness), [~] H6.13: Increasing `read_dynamic_near()` polling rate from `1 Hz` to `5–10 Hz` — 🚧 BLOCKED (depends on `H6.12`; `door_wait` already `0.2–1.0s` via `H1.4a`), [~] H6.14: Precomputing `inv_q` and `inv_scale` on `Shape` — 🚧 BLOCKED (requires `.wfscene` scaled-mesh micro-benchmark harness), [~] H6.16: Separating `Shape` world AABBs (`lo`, `hi`) into a contiguous SoA array — 🚧 BLOCKED (requires `.wfscene` 2000-shape micro-benchmark harness), [~] H6.19: Filtering out-of-bounds static PhysX shapes during `Geometry::from_shapes` — 🚧 BLOCKED (requires passing `TilePlacement` AABBs into `Geometry::read` pipeline) (+13 more)

### Community 34 - "mission_stats.py"
Cohesion: 0.07
Nodes (28): Any, Process, classify_and_format_item(), diff_inventories(), EELogParser, extract_inventory_json_from_buffer(), find_warframe_pid(), InventorySnapshot (+20 more)

### Community 37 - "token_overlay.py"
Cohesion: 0.28
Nodes (8): InteractiveFilterTest, obj(), count_types(), is_interactive(), matches_selection(), object_categories(), External, read-only Windows overlay with object type selection. Run: python…, Classify observed object models, avoiding separate effect/marker proxies.

### Community 38 - "wf_nav/src/mpc.rs"
Cohesion: 0.14
Nodes (28): Condvar, background_mpc_worker_returns_fresh_plan_asynchronously(), candidate_actions(), combat_aim_glide_request_chains_aim_glide_in_flight(), geom_with_boxes(), has_side_wall(), low_ceiling_prunes_bullet_jump_and_picks_ground_roll_or_slide(), MpcAction (+20 more)

### Community 39 - ".update"
Cohesion: 0.20
Nodes (13): Context, CreationContext, Painter, Ui, aim_tab(), category_selection_respects_rarity_and_unions_with_manual_selection(), configure_overlay_window(), hotkey() (+5 more)

### Community 56 - "7. Multi-Layer Cache, Persistence & Startup"
Cohesion: 0.10
Nodes (21): 7. Multi-Layer Cache, Persistence & Startup, [~] H7.11: Compressing `WFM1` (`meshes/*.bin`) and `WFC1` (`clearance/*.bin`) with `LZ4` (`lz4_flex`) shrinks disk footprint — 🚧 BLOCKED (requires adding external `lz4_flex` crate to `Cargo.toml`), [~] H7.13: Implementing true LRU eviction (updating file `mtime` on cache hit) — 🚧 BLOCKED (requires `filetime` crate or Win32 `SetFileTime` wrapper), [~] H7.14: Caching an in-memory `HashSet<String>` of existing cache keys per directory — 🚧 BLOCKED (requires cold-miss syscall bench; `H7.2`/`H7.3` RAM cache already serves warm hits with 0 syscalls), [~] H7.15: Offloading disk saves to a bounded background writer channel — 🚧 BLOCKED (requires shutdown flush hook in `main.rs`; `H7.9`/`H7.18` already made saves atomic), [~] H7.17: Storing `Mesh` in `WFM1` as indexed `(verts, tris)` — 🚧 BLOCKED (breaks existing `WFM1` disk cache corpus format; needs `WFM2` migration), [~] H7.19: Deriving `BUILD_TAG` dynamically from `Warframe.x64.exe` PE header — 🚧 BLOCKED (requires plumbing live PE timestamp before `cache_root()` init), [~] H7.1: Replacing `SHA-256` in `hash_hex16()` with `xxh3` / `blake3` — 🚧 BLOCKED (requires external crate + invalidates existing disk cache hashes) (+13 more)

### Community 57 - "1. Obstacle Clearance & Drop Recovery"
Cohesion: 0.17
Nodes (12): 1. Obstacle Clearance & Drop Recovery, [x] H1.1: Balcony-railing drop jump (`down && close_block/chest_wall`) + stuck `close_block` jump eliminates -7.5s/-24.8s traps on live Ukko — ❌ FAIL (score: 2/10 | 45.8s focus_lost, stuck=44.2s), [x] H1.1a: Unconditional stuck-escape (`Jump` at >=450ms + lateral sidestep/roll at >=900ms under low ceiling) eliminates non-dead-end snags without backtracking — ✅ PASS (score: 8/10 | stuck=0.0-2.1s, wh=0, bt=0, no_route=0.0s), [x] H1.2: Moving self-revive `[X]` outside `if dead_end` (trigger on `d3 < 0.15m` for `>= 2.8s`) recovers from open-room deaths in ~5s instead of hanging 42.8s — ❌ FAIL (score: 4/10 | 60.7s stuck_timeout during Capture [X] at 0.60m), [x] H1.2a: Holding `[X]` for 2.2s inside `interact_capture` after 7.5s stall recovers from deaths during Capture `[X]` — ❌ FAIL (score: 6/10 | revived via `[X]`, but died 6.2m away first and ran out of bleed timer), [x] H1.2b: Universal 4.5s immobile `[X]` self-revive in `ожидание маршрута` + 5.5s `interact_capture` fallback recovers from deaths anywhere in <= 8s — ✅ PASS (score: 8/10 | Capture [X]=10.3s, wh=0, bt=0, cam_accel=58.0), [x] H1.3: Suppressing `Bullet Jump` / `Jump` inside active `MovingPlatform` (Void elevator shafts) prevents mid-shaft ceiling snags (`-18.9s` capture/evac trap) — ✅ PASS (score: 8/10 | implemented in walk_core.rs, Probe #23 wh=0, bt=1), [x] H1.4: Lowering `door_wait_gap_m` (`2.3m -> 1.7m`) cuts `door_wait` from `3.6s` to `<= 1.5s` without door-leaf collisions — ✅ PASS (score: 9/10 | door_wait=0.7s, wh=0 on doors) (+4 more)

### Community 70 - "Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²)"
Cohesion: 0.25
Nodes (7): 10. Ukko gameplay time across consecutive layouts, 3. Capture Target Engagement & TTK, Goal: Complete Void Capture (Ukko) cleanly in <= 70.0 s (wall_hits=0, backtracks<=1, cam_accel<=75 rad/s²), [x] H3.1: Closing to <= 16m before firing keeps `aiming <= 5.0s` — ❌ FAIL (score: 3/10 | Capture=94.5s, aiming=22.0s, melee=12.3s), [x] H3.1a: Capture fire range `<= 10.0m` + LMB suppression during `< 2.4m` melee `[E]` cuts Capture to `<= 35.0s` — ❌ FAIL (score: 5/10 | Capture=92.2s, aiming=11.5s, melee<3s), [x] H3.1b: Airborne Capture fire `<= 20.0m` + grounded `<= 12.0m` + moving melee `< 2.6m` cuts Capture (`цель + [X]`) to `<= 35.0s` — ✅ PASS (score: 9/10 | Цель=34.3s 12.1m/s, aiming=3.2s, wh=0, bt=0), [x] H3.2: Suppressing unnecessary `Jump`/`BJ`/`Roll` around Capture Target (`capturing` within `4.5m` on same floor) + raising `[X]` interact arrive radius (`1.15 -> 1.85m`, `120ms` hold) eliminates jumping/orbiting around target — ✅ PASS (score: 10/10 | Цель=11.1s + [X]=6.9s = 18.0s, wh=0, bt=0, st=0)

### Community 71 - "V"
Cohesion: 0.06
Nodes (63): FnOnce, V, actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box() (+55 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "recording.rs"
Cohesion: 0.07
Nodes (61): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+53 more)

### Community 76 - "Design: Unified Zero-Collision Movement, Routing, Parkour & Combat Core"
Cohesion: 0.07
Nodes (28): 1. Intent & Why Now, 1A. Clearance-First Routing (`nav.rs`, `router.rs`), 1B. Pure Unified Movement Core (`walk_core`), 2. Goals, Non-Goals & Anti-Goals, 2A. Single 250 Hz `InputArbiter`, 2B. Complete Parkour Grammar & 2-Step Validation, 3. Hard Constraints, 3A. Read-Only Vitals & Weapon State (`reader.rs`) + Verification Gate (+20 more)

### Community 77 - "Nav"
Cohesion: 0.06
Nodes (59): astar_matches_dijkstra_cost_and_falls_back_on_teleports(), balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), capsule_inset_funnel_keeps_margin_off_sharp_corners(), cell(), clear_balcony_climb(), clear_vertical(), clearance_weighted_search_prefers_wide_corridor_over_wall_hugging_path(), components_stay_apart_without_a_link() (+51 more)

### Community 78 - "cinematics.rs"
Cohesion: 0.18
Nodes (12): Clock, finish_since(), MissionOutcome, Arc, Instant, Option, RwLock, String (+4 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.29
Nodes (6): Combat & Loadout, Mission timing, Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 81 - "entity_dump.py"
Cohesion: 0.22
Nodes (22): Exception, capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword(), Read the current Warframe RegionMgr object registry without modifying the… (+14 more)

### Community 85 - "describe"
Cohesion: 0.29
Nodes (7): describe(), main(), Human-readable descriptions of runtime classes, with conservative fallbacks.…, Return (label, kind, basis); only exact descriptions lack the ≈ mark., snapshot_mapping(), visible_label(), EntityNamesTest

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 87 - "walk_core.rs"
Cohesion: 0.13
Nodes (35): right_xz(), adaptive_lookahead(), ahead(), aoe_standoff_steers_away_and_dead_vitals_triggers_immediate_revive(), bj_reject_reason(), camera_arbiter_has_no_ringing_under_real_game_transport_delay(), camera_arbiter_stays_silent_inside_deadzone_and_bounds_angular_acceleration(), crouch_slide_under_low_lintel_and_aim_glide_in_combat_and_wide_gap() (+27 more)

### Community 88 - "CameraArbiter"
Cohesion: 0.24
Nodes (4): camera_arbiter_blends_after_aim_handoff_and_grants_brief_critical_priority(), CameraArbiter, CameraStep, Default

### Community 89 - "11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore)"
Cohesion: 0.08
Nodes (24): 11. Unified Core (Clearance-First Routing + 250 Hz InputArbiter + Predictive CombatCore), [ ] H11.19: Railing-hop `Jump` in `downed_stop` Capture `[X]` (`speed < 0.8 && (wait_s >= 1.2 || stop_dy > 1.0)`) + moving Melee `[E]` approach during `combat_target` (`stop_dist > 1.0`) — ⏳ IN_PROGRESS, [x] H11.10: Fix `ballistic_arc_check_with_dynamic` floor-clip (`y+0.34 -> y+0.48`), widen `straight_run` chord re-anchor (`2.0 -> 2.8m`), widen airborne-only corner pre-rotation (`5.0 -> 7.0m`), and add `50ms` `vy_ground` window — ⚠️ PARTIAL (score: 7/10 | Run #2 improved to 87.92s with Захват: эвакуация 55.9s wh=0 bt=0, Capture [X] 6.6-8.0s clean, but AirRoll/BJ still 54% because cam_forward 16m raycast crushed bj_clear on slight 12-18° angles, and Run #3 hit extraction_lost=44 outside 14m snap), [x] H11.11: Limit `cam_forward` launch clearance check to `4.5m` (clamp only if `!cam_ceil` or `< 3.6m`) + widen `exit_comp` snap to `30.0m` — ⚠️ PARTIAL (score: 7/10 | AirRoll/BJ jumped 54%->77.6%, ground dropped to 26% in #1, close_block 3.9s in #1, Run #2 89.5s gameplay with Захват: эвакуация bt=0, but Run #3 hit extraction_lost=59 with selected.len()==2), [x] H11.12: Smooth 36° doorway centering in `avoid_obstacles_3d` + `air_roll_after_ms = 145` + generalized `pcomp -> tcomp` 30m snap — ⚠️ PARTIAL (score: 6/10 | 2/3 mission_complete with wh=0/0/0, Run #2 98.06s zero-incident wh=0 bt=0 stuck=0.2s, but air_roll_after_ms=145 dropped AirRoll/BJ 77.6%->60.9% and 7m pre-rotation raised unaligned=504), [x] H11.13: Rhythmic Speed-Slide (`260ms` Ctrl / `260ms` Sprint) on ground Sprint & turns + revert `air_roll_after_ms = 90` and airborne pre-rotation `5.0m` — ✅ PASS (score: 8/10 | 3/3 mission_complete, 87.59s on 1048m and 93.03s on 1163m with bt=1 stuck=0.2s, AirRoll/BJ=84.7% in #2, Capture [X] 6.6-6.9s, no_route=0.0s, wall_clips=4), [x] H11.14: Calibrate `cam_px_per_rad = 650.0` + flat-corridor `BJ -> AirRoll -> DJ` (`>= 14m`) + Speed-Slide from `4.2 m/s` — ❌ FAIL (score: 3/10 | cam_px_per_rad=650 overshot camera and flat DJ=23-26 hit lintels -> wh=5, AirRedirect=27-43, close_block=18.0s; Run #2 hit extraction_lost=33 on disconnected room > 30m from ecomp), [x] H11.15: Revert `H11.14` regressions + `router.rs` `frontier_goal` fallback for disconnected tiles + `cam_omega=26.5, cam_max_vel=13.8` (`<= 72 rad/s²`) + `280/180ms` Speed-Slide — ✅ PASS (reliability: 3/3 mission_complete, 0 extraction_lost, 0.0s no_route, AirRoll/BJ=80.4%, AirRedirect=6 in #1; gameplay 92.64s / 164.31s / 98.59s) (+16 more)

### Community 90 - "dev_api.rs"
Cohesion: 0.15
Nodes (28): RgbImage, BitmapInfoHeader, capture_dir(), capture_screen_rect(), crop_rect(), draw_circle(), draw_disc(), draw_line() (+20 more)

### Community 92 - "5. Camera Arbiter, Input Timing & Phase Transitions"
Cohesion: 0.29
Nodes (7): 5. Camera Arbiter, Input Timing & Phase Transitions, [x] H5.1: Reducing `BJ` key-pulse hold overlap (`Ctrl` -> `Space` gap `20ms`) cuts `Старт BJ` ground delay — ✅ PASS (score: 9/10 | already 20ms in KeyPulseQueue::enqueue_bj, 0 misfires), [x] H5.2: Keeping `W + Shift` held continuously through `BJ` / `AirRoll` / `GroundRoll` pulses prevents mid-corridor micro-decelerations — ✅ PASS (score: 9/10 | verified in hold_with_pulses + unit test), [x] H5.3: Pre-rotating camera toward the *next* route segment when `< 4.5m` from a corner while airborne lands already aligned (`bj_reject: unaligned < 100`) — ✅ PASS (score: 9/10 | unaligned=50, Sprint(turn)=62, cam_accel=59.1), [x] H5.4: Shortening `aim` -> `nav` camera handoff grace (`350ms -> 180ms`) resumes parkour immediately after Capture target downs — ✅ PASS (score: 9/10 | Probe #23 Capture [X]=6.5s, wh=0, bt=0), [x] H5.5: Holding `[X]` (`120ms`) and arriving at `stop_dist <= 1.85m` (instead of `1.15m`) cuts `Захват: захватить [X]` from `8.0s` to `<= 7.0s` — ✅ PASS (score: 9/10 | 6.9s, wh=0, bt=0, st=0), [x] H5.6: `cam_px_per_rad=420.0` calibration against actual Warframe FOV/sensitivity keeps `cam_accel` bounded without overshoot — ✅ PASS (score: 9/10 | Probe #22/#24 cam_accel max=58.0 rad/s² <= 72)

### Community 93 - "Path"
Cohesion: 0.06
Nodes (68): Path, OffMeshKind, OffMeshLink, Option, abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration() (+60 more)

### Community 94 - "Shared"
Cohesion: 0.16
Nodes (28): apply_ctrl(), build_objects_response(), build_report(), build_route_response(), build_samples_response(), build_state(), build_state_returns_without_deadlock(), build_tiles_list() (+20 more)

### Community 95 - "5. Дизайн по этапам"
Cohesion: 0.09
Nodes (21): 1. Зачем, 2. Цели, не-цели, анти-цели, 3. Ограничения, 4. Подходы (выбор пользователя: B, C — опционально), 5. Дизайн по этапам, 6. Что решил пользователь, 7. Мои решения (можно поправить) и что оставлено исполнителю, 8. Риски (+13 more)

### Community 96 - "dxz"
Cohesion: 0.25
Nodes (11): CombatMovementHint, dxz(), nearest_forward_geom(), plan_three_tier(), Option, Vec, segment_geom(), segment_geom_high_bj_arc_never_jumps_back_to_leg_zero() (+3 more)

### Community 97 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 99 - "Capture"
Cohesion: 0.29
Nodes (4): Capture, Instant, Option, Self

### Community 100 - "cs2_export.py"
Cohesion: 0.38
Nodes (5): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…

### Community 102 - "8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses)"
Cohesion: 0.17
Nodes (12): 8. Backtrack & Unnecessary Turns (Priority Root-Cause Hypotheses), [x] H8.10: `avoid_obstacles` deflecting `steered_xz` while `look_pt` remains on raw route and `ahead()` aiming through corner walls into doorframes causes `close_block=4.3s` and repeated heading corrections — ✅ PASS (score: 9/10 | close_block 4.3s->0.1s, AirRedirect 11->1, wh=0), [x] H8.10a: Upgrading `H8.10` corner clamp to `corridor_sweep(player, goal, 0.42)` + suppressing `BJ` into closed `DoorLeaf < 5.5m` (`H1.4a`) eliminates Probe #20 doorframe/arch snags (`-10.4s`, `-9.9s`) — ✅ PASS (score: 9/10 | close_block 18.6->1.8s, door_wait 1.5->0.2s, wh=0), [x] H8.1: [PRIORITY] `is_dead_end()` casts `±60°` rays toward `out.goal` (`ahead` 7.6m around corners, through walls) instead of the immediate waypoint `route_pts[s+1]`, causing false `dead_end -> Backtrack (Обход 360°)` + bogus `avoid_zone` in valid doorways — ✅ PASS (score: 9/10 | Probe #18 bt=0, Probe #21 Evac bt=0 wh=0), [x] H8.2: [PRIORITY] `H5.3` airborne corner pre-rotation (`!inp.grounded && end_dxz < 4.5m -> look at pts[s+2]`) snaps `look_pt` BACK to segment `s` on the first grounded tick, causing back-and-forth camera whip (`cam_accel max=92.5 rad/s²`) and extra turns — ✅ PASS (score: 9/10 | cam_accel max 92.5->64.8, Sprint(turn) 288->41, unaligned 110->14), [x] H8.3: [PRIORITY] `LockedLeg::from_route` leaves `pts[0]` behind player when `corridor_sweep(player, pts[1], 0.36)` clips a doorframe, and `engine.reset_leg()` clears `min_tail = None`, pulling the bot backward on route refreshes (`route_refreshes=123`) — ✅ PASS (score: 9/10 | Probe #23 bt=1, wh=0, 0 backward snaps), [x] H8.4: [PRIORITY] `no_route_since >= 900ms` (`route_broken`) and `no_progress` (`1300ms` instant `backtrack_after_ms` clamp) trigger premature `Backtrack` before lateral sidestep/jump escape finishes — ✅ PASS (score: 9/10 | Probe #23 bt=1, no_route=0.0s, stuck=0.1s), [x] H8.5: [PRIORITY] `nav.rs` `guard_corridor_integrity` falls back to raw zigzag navmesh centroids and `simplify_with_clearance` stops merging gentle bends, producing unnecessary micro-turns — ✅ PASS (score: 8/10 | AirRoll/BJ=80.7%, Evac=31.2s, wh=0, bt=1) (+4 more)

### Community 103 - "9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry"
Cohesion: 0.33
Nodes (6): 9. Sub-70s Wall-Clock Speed, Zero-Loop Escape & Clean Telemetry, [ ] H9.2a: Adding head-height (`+1.65m`) ray to `best_open_dir()` prevents wedging deeper under sloped staircase overhangs (`tile=f1cc963b218b0971`) — ⏳ TODO, [x] H9.1: Widening `straight_run()` gentle-bend tolerance (`cos >= 0.766` = 40°, stub re-anchor `< 2.0m`) cuts `Sprint (turn)` (`506 -> <= 260`) — ✅ PASS (score: 9/10 | Sprint(turn) 506->184, unaligned 346->128, wh=0), [x] H9.2: Upgrading `best_open_dir()` (knee-height `+0.35m` ray, `bias * 1.5`, camera turn in `bt.escape`) eliminates `attempt=8..35` repeat backtrack loops — ❌ FAIL (score: 4/10 | Probe #27 #2/2 still hit attempt=20 under sloped staircase overhang on tile f1cc963b218b0971), [x] H9.3: Filtering teleport/cutscene speed spikes (`> 45 m/s`) in `wf-dev` trace summary/report restores accurate `avg_speed` / `max_speed` telemetry — ✅ PASS (score: 10/10 | max_speed 25355->37.2 m/s, realistic avg_speed 9.0 m/s), [x] H9.4: Excluding extraction cutscene (`extracting && stop_dist < 6.0m && spd < 0.8`) from `close_block`/`slow` time-loss accounting removes the fake `-10.2s [close_block]` hole on Liset dock — ✅ PASS (score: 10/10 | -10.2s Liset hole gone in Probe #27 Run #1)

### Community 104 - "Geometry"
Cohesion: 0.22
Nodes (13): capsule_hits_dyn(), Capsule, DynamicObstacle, Geometry, ballistic_arc_check(), ballistic_arc_check_with_dynamic(), capsule_hits_dynamic(), capsule_hits_dynamic_ex() (+5 more)

### Community 107 - "input_arbiter.rs"
Cohesion: 0.08
Nodes (53): Value, focused(), hold(), player(), Option, Result, RwLock, String (+45 more)

### Community 124 - "WalkCounters"
Cohesion: 0.33
Nodes (3): LoadoutPolicyDto, Self, WalkCounters

### Community 125 - "execute_input"
Cohesion: 0.40
Nodes (5): execute_input(), send_mouse_btn(), send_unicode_char(), InputRequest, InputResponse

### Community 129 - "HpaGraph"
Cohesion: 0.12
Nodes (22): AbstractEdge, AvoidZone, CrossingEdge, disconnected_tiles_return_none(), empty_tiles_uses_spatial_grid_fallback(), extract_portals(), HpaGraph, HpaPortal (+14 more)

### Community 130 - "flow_field.rs"
Cohesion: 0.07
Nodes (52): exact_centered_corridor_clear(), exact_standing_corridor_clear(), fast_segment_precheck(), Option, sample_clearance(), segment_dist_sq(), map_action(), read_vec3() (+44 more)

## Knowledge Gaps
- **234 isolated node(s):** `warframe-overlay`, `wf_nav`, `WfNavStatus`, `WfNavActionId`, `LazyThetaQuery<'a>` (+229 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **20 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Nav` connect `Nav` to `dxz`, `HpaGraph`, `flow_field.rs`, `router.rs`, `wf_nav/src/mpc.rs`, `theta_star.rs`, `combat_core.rs`, `walk_core.rs`, `Path`?**
  _High betweenness centrality (0.098) - this node is a cross-community bridge._
- **Why does `Geometry` connect `Geometry` to `dxz`, `router.rs`, `flow_field.rs`, `wf_nav/src/mpc.rs`, `V`, `theta_star.rs`, `reader.rs`, `recording.rs`, `cache.rs`, `Nav`, `combat_core.rs`, `WalkEngine`, `walk_core.rs`, `Path`?**
  _High betweenness centrality (0.093) - this node is a cross-community bridge._
- **Why does `Shared` connect `Shared` to `router.rs`, `walk.rs`, `.update`, `reader.rs`, `input_arbiter.rs`, `recording.rs`, `cinematics.rs`, `combat_core.rs`, `main.rs`, `dev_api.rs`, `execute_input`?**
  _High betweenness centrality (0.063) - this node is a cross-community bridge._
- **What connects `warframe-overlay`, `wf_nav`, `WfNavStatus` to the rest of the system?**
  _234 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `router.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.11843137254901961 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `2. Parkour Cadence & Corridor Speed` be split into smaller, more focused modules?**
  _Cohesion score 0.1 - nodes in this community are weakly interconnected._
# Graph Report - warframe-tools  (2026-11-26)

## Corpus Check
- 128 files · ~122,382 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 1299 nodes · 3480 edges · 95 communities (77 shown, 18 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 68 edges (avg confidence: 0.87)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `2d8cf631`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- router.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- stats.py
- walk.rs
- Geometry
- Nav
- reader.rs
- Process
- Object
- cache.rs
- main.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- aim.rs
- Rust overlay
- presets.rs
- dev_api.rs
- route.rs
- Two-Stage Maneuver Planner, Commitment FSM, and Landing Slide
- token_overlay.py
- shieldchk.py
- entity_dump.py
- ExportTests
- Per-Tile PhysX Surface Graph, Static Edge Pruning, and Portal-Aware Floor Routing
- read_http_request
- nav_mesh_probe.py
- Two-Mode Route Lifecycle and Corridor Integrity Guard
- describe
- Process
- chk2.py
- ver.py
- ver2.py
- handle_request
- Recorder
- warframe-overlay
- ProcessDiscoveryTests
- scripts/wfmem.py
- Hybrid World Model (Navigation Mesh + Two-Layer PhysX)
- 0002-unified-movement-core.md
- Issue tracker: GitHub
- cs2_export.py
- wf_sim.rs
- triage-labels.md
- Warframe Tools — Navigation & Movement
- Per-Tile 3D Clearance Field and Capsule-Swept Ballistic Arcs
- Domain Docs
- walk_core.rs
- Angular Spring-Damper Camera Arbiter
- wf_dev.rs

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 66 edges
2. `Nav` - 62 edges
3. `Process` - 60 edges
4. `start()` - 33 edges
5. `Object` - 29 edges
6. `handle_request()` - 28 edges
7. `Shared` - 28 edges
8. `room()` - 28 edges
9. `Process` - 26 edges
10. `Mesh` - 23 edges

## Surprising Connections (you probably didn't know these)
- `lookahead_follows_the_path_and_stops_at_a_jump()` --calls--> `ahead()`  [INFERRED]
  wf_tools/rust_overlay/src/walk.rs → wf_tools/rust_overlay/src/walk_core.rs
- `monotonic_progress_prevents_backtracking_on_hairpin()` --calls--> `nearest_forward()`  [INFERRED]
  wf_tools/rust_overlay/src/walk.rs → wf_tools/rust_overlay/src/walk_core.rs
- `array()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `extract_level()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py
- `sample()` --uses--> `ReadError`  [INFERRED]
  scripts/nav_mesh_probe.py → scripts/dumper/entity_dump.py

## Import Cycles
- None detected.

## Communities (95 total, 18 thin omitted)

### Community 1 - "router.rs"
Cohesion: 0.12
Nodes (43): Path, background_physx_surface_upgrade_preserves_committed_prefix_underfoot(), bbox(), build(), build_directive(), build_with_lifecycle(), Cache, classify_route_mode() (+35 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 4 - "dev_proto.rs"
Cohesion: 0.11
Nodes (45): BallisticProfileDto, CacheStatsDto, CameraArbiterDto, ClearanceTileStatusDto, CtrlRequest, default_layer(), DumpRequest, DynamicObstacleDto (+37 more)

### Community 5 - "stats.py"
Cohesion: 0.53
Nodes (9): decode(), link(), main(), Read-only stats for Warframe SHA-256 dae1002...35aabdb. Example: python…, read(), require_vtable(), reserve_ammo(), snapshot() (+1 more)

### Community 6 - "walk.rs"
Cohesion: 0.07
Nodes (54): active_avoid_zones(), adaptive_lookahead(), at_the_edge_the_drop_is_taken_and_aims_past_the_edge(), avoid_penalty(), avoid_radius(), Backtrack, best_open_dir(), best_open_dir_picks_open_exit_out_of_three_walled_dead_end() (+46 more)

### Community 7 - "Geometry"
Cohesion: 0.06
Nodes (62): Iterator, M, V, actor_array(), actors(), add(), Capsule, capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray() (+54 more)

### Community 8 - "Nav"
Cohesion: 0.07
Nodes (53): balcony_climb_clears_railing_and_rejects_solid_ceiling_overhang(), cell(), center_waypoints_shifts_wall_hugging_vertex_toward_corridor_center(), clear_balcony_climb(), clear_vertical(), components_stay_apart_without_a_link(), cross(), d3() (+45 more)

### Community 9 - "reader.rs"
Cohesion: 0.11
Nodes (55): AtomicBool, Drop, Name, LinkKind, all_types(), blocks_movement(), build_frame(), Capture (+47 more)

### Community 11 - "Object"
Cohesion: 0.08
Nodes (37): Box, Object, Capture, Instant, Option, Self, Exterminate, Instant (+29 more)

### Community 12 - "cache.rs"
Cohesion: 0.08
Nodes (63): active_respawn_pits_count(), active_tiles(), affine_matrix_inverse_roundtrips_rotated_and_translated_points(), AvoidSpot, build_world_clearance(), build_world_surfaces(), cache_root(), CacheRuntimeStats (+55 more)

### Community 13 - "main.rs"
Cohesion: 0.09
Nodes (39): Color32, Context, CreationContext, Painter, Pos2, Ui, Visuals, aim_tab() (+31 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 18 - "aim.rs"
Cohesion: 0.11
Nodes (23): FnOnce, Aim, blocks_view(), game_focused(), Input, key_name(), move_mouse(), nav_has_priority() (+15 more)

### Community 20 - "presets.rs"
Cohesion: 0.28
Nodes (16): clean_name(), format(), join(), load(), parse(), path(), Preset, round_trip_and_bad_lines_are_skipped() (+8 more)

### Community 21 - "dev_api.rs"
Cohesion: 0.13
Nodes (37): Into, RgbImage, T, BitmapInfoHeader, capture_dir(), capture_screen_rect(), crop_rect(), do_raycast() (+29 more)

### Community 22 - "route.rs"
Cohesion: 0.24
Nodes (11): collinear_points_are_visited_in_distance_order(), length(), path_len(), plan(), pts(), radar_basis(), radar_follows_camera_yaw(), Option (+3 more)

### Community 25 - "token_overlay.py"
Cohesion: 0.21
Nodes (14): main(), Read-only data feed for the Rust overlay. One JSON frame per line on stdout., InteractiveFilterTest, obj(), count_types(), game_window(), is_interactive(), main() (+6 more)

### Community 27 - "entity_dump.py"
Cohesion: 0.30
Nodes (16): Exception, capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword(), Read the current Warframe RegionMgr object registry without modifying the… (+8 more)

### Community 30 - "read_http_request"
Cohesion: 0.50
Nodes (4): TcpStream, read_http_request(), Vec, write_json()

### Community 31 - "nav_mesh_probe.py"
Cohesion: 0.23
Nodes (11): array(), decode_polygons(), extract_level(), main(), Read candidate navigation polygons from the current game's LevelInfo objects.…, sample(), transform_point(), mesh_graph() (+3 more)

### Community 33 - "describe"
Cohesion: 0.29
Nodes (7): describe(), main(), Human-readable descriptions of runtime classes, with conservative fallbacks.…, Return (label, kind, basis); only exact descriptions lack the ≈ mark., snapshot_mapping(), visible_label(), EntityNamesTest

### Community 34 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 39 - "handle_request"
Cohesion: 0.16
Nodes (27): apply_ctrl(), build_objects_response(), build_route_response(), build_samples_response(), build_state(), build_state_returns_without_deadlock(), build_tiles_list(), build_trace_summary() (+19 more)

### Community 56 - "Recorder"
Cohesion: 0.17
Nodes (15): build_report(), flush_tile_visit(), push_event(), Recorder, Default, Instant, VecDeque, Sample (+7 more)

### Community 71 - "scripts/wfmem.py"
Cohesion: 0.20
Nodes (4): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 76 - "cs2_export.py"
Cohesion: 0.38
Nodes (5): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…

### Community 78 - "wf_sim.rs"
Cohesion: 0.19
Nodes (19): collect_scenes(), grid_room(), LoadedScene, main(), PhysicsParams, Default, Option, PathBuf (+11 more)

### Community 80 - "Warframe Tools — Navigation & Movement"
Cohesion: 0.40
Nodes (4): Route Lifecycle, Traversal & Control, Warframe Tools — Navigation & Movement, World Model

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 90 - "walk_core.rs"
Cohesion: 0.05
Nodes (63): Default, TraceSample, TuneParams, DynamicObstacle, binary_wfs1_scene_dump_roundtrips_compactly(), Option, Result, Self (+55 more)

### Community 99 - "wf_dev.rs"
Cohesion: 0.21
Nodes (29): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), check(), exec_mission_step(), http_call(), load_missions() (+21 more)

## Knowledge Gaps
- **44 isolated node(s):** `warframe-overlay`, `Aim`, `Input`, `BitmapInfoHeader`, `RawKeyInput` (+39 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **18 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `router.rs`, `walk.rs`, `Nav`, `reader.rs`, `cache.rs`, `wf_sim.rs`, `walk_core.rs`?**
  _High betweenness centrality (0.109) - this node is a cross-community bridge._
- **Why does `Shared` connect `handle_request` to `router.rs`, `walk.rs`, `reader.rs`, `main.rs`, `aim.rs`, `dev_api.rs`?**
  _High betweenness centrality (0.089) - this node is a cross-community bridge._
- **Why does `Nav` connect `Nav` to `router.rs`, `walk.rs`, `Geometry`, `main.rs`, `wf_sim.rs`, `walk_core.rs`?**
  _High betweenness centrality (0.067) - this node is a cross-community bridge._
- **What connects `warframe-overlay`, `Aim`, `Input` to the rest of the system?**
  _44 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `router.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.11607843137254902 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
- **Should `dev_proto.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.10730804810360776 - nodes in this community are weakly interconnected._
# Graph Report - warframe-tools  (2026-12-10)

## Corpus Check
- 193 files · ~478,079 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 5546 nodes · 14595 edges · 427 communities (205 shown, 222 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 412 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `f0c60796`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- vertical_recovery.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- wayland.rs
- nav_v2_adapters_tests.rs
- ability_probe.py
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- margin
- reader.rs
- geometry_audit.rs
- KeySequencer
- tau
- hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- dxz
- wf_mem/src/lib.rs
- ocr_worker.rs
- .new
- ReachabilityTable
- types.ts
- tas_combat.rs
- osstr
- sys_x11_linux.rs
- UnifiedTasConfig
- navmesh_triangulate_tests.rs
- HazardDetector
- SensedEntity
- triangulate.rs
- App.tsx
- corridor_dp.rs
- ability_reader.rs
- Warframe Tools
- indoor_navmesh_router_tests.rs
- IndoorNavMesh
- vitals.rs
- devDependencies
- ffi.rs
- replay_cmd.rs
- input_lease.rs
- Card
- ui_vision.rs
- compilerOptions
- String
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- GoalRouter
- InteractiveBarrier
- digest
- PredictiveInputArbiter
- TacticalSkillExecutor
- modal_worker.rs
- replay.rs
- firemode
- SkillContext
- cipher_fallback_timeout_s
- FakeMem
- engine.rs
- pipeline.rs
- ref:stylesheet:apps/wf-overlay/src/index.css
- ControlPanel.tsx
- eelog.rs
- abilities_store.rs
- bounty_npcs
- DirectorObservation
- permissions
- Geometry
- workers.rs
- resolve_vitals_offsets_from_pe_bytes
- ability_controller_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- nav_v2_executor_tests.rs
- Shared
- nav_v2_vertical_recovery_tests.rs
- replay_3d.rs
- build_full_fixture
- capability_reader.rs
- wf-bot/src/main.rs
- navmesh_overlay.rs
- audit_replay_dir
- nav_v2_pipeline_tests.rs
- Iso
- InputLeaseOwner
- inputleaseowner
- overlay.rs
- String
- wf_recast_shim.cpp
- WfSolidBox
- director_tests.rs
- angular_diff_rad
- NavV2Pipeline
- tauri.conf.json
- dev_api.rs
- PortauState
- replay_inspector.rs
- wf_spatial/build.rs
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ReplayApp
- uinput_linux.rs
- ocr_worker.py
- plan_parkour_chain
- capture.rs
- start
- PhysicsModel
- R
- definitions
- Rust overlay
- build_hud_fixture
- definitions
- InterfaceTabs.tsx
- Навигация и маршрут на миникарте
- entity_dump.py
- properties
- Option
- Option
- funnel_elastic_band_tests.rs
- triage-labels.md
- ReplaySession
- ioctl
- SigScannerTests
- SCurveCameraArbiter
- TileCoord
- properties
- wf_autopilot/src/portau.rs
- reachability_tests.rs
- RcGuard
- AsyncReplayWriter
- wf_spatial/src/physics.rs
- WfQueryFilter
- minigames.rs
- Issue tracker: GitHub
- wf_recast_shim.h
- SpatialFailureMemory
- sys_input_linux.rs
- adapters.rs
- super
- EspConfigDto
- .with_backend
- EspCanvas.tsx
- Domain Docs
- start_as_start_eelog
- live.rs
- plan_indoor_navmesh_with_dynamics
- Handoff: кросс-платформенная поддержка Linux + Wayland + KDE
- webviews
- webviews
- root_cause.rs
- landscape/mod.rs
- Decision
- CapabilityRemote
- PortauStateDto
- Local3DPath
- replay_geo.rs
- WorldBarrierWorker
- offmesh_links.rs
- permissions
- AgentState
- permissions
- ARCHITECTURE.md
- Capability
- portau_worker.rs
- Capability
- api.ts
- nav_v2_world_tests.rs
- ExportTests
- desktop-schema.json
- CapabilityRemote
- windows-schema.json
- physx.rs
- ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment)
- PxPerRadCalibrator
- Self
- ADR-0031: Автономная подсистема способностей на чтении памяти (`Ability System`)
- recast_ffi_tests.rs
- generate_parkour_links
- ADR-0032: Солвер мини-игры Portau на экранном CV и раздел «Интерфейс» в WF Overlay
- .read
- ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target)
- ProcessDiscoveryTests
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- agentstate
- WfTilePolyMesh
- align2
- String
- analyze_path_clearance
- angular_error_to_dir
- AbilityBuildParams
- WfBakeConfig
- 3. Как проверять
- ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека
- arc
- area_hazard
- area_low_ceil
- arrivaltargetkind
- asyncreplaywriter
- atomenum
- local
- Option
- ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision
- ADR-0027: Corridor Maneuver Plan и Action Safety Tube
- audit_corridor_clips
- bindshortcutsoptions
- body
- borderedge
- bounty_confirm_norm
- bounty_tier_slot_norm
- bufread
- buildhasherdefault
- carryable_items
- carryitemkind
- cipher_consoles
- ciphersolverworker
- clearanceclass
- code
- color32
- combataction
- combatevalinput
- command
- compute_ground_wasd
- connectionext_as
- consolehackingworker
- consolesolverworker
- cornerradius
- corpus_hex_pitch_h
- corpussolverworker
- corridoredgekind
- corridorrebuildevent
- createsessionoptions
- default_corpus_hex_centers
- deserialize
- desynccorrection
- desyncobserver
- detect_world_topology
- directorconfig
- directorobservation
- dxz_cols
- dxz_max
- dy_min
- dy_rows
- dynamicshape
- elevator_markers
- emitter
- eye_height_m
- flatinputowner
- flight_boost_min_chord_m
- flight_los_scan_m
- flight_wall_repulsion_clr_m
- floor
- fontid
- frac_1_sqrt_2
- frame_gauss
- frame_nova
- frame_titania
- frame_volt
- frame_wukong
- frame_zephyr
- framekind
- globalshortcutext
- globalshortcuts
- grid_step
- grineer_hit_tolerance_rad
- grineerpin
- grineersolverworker
- gtkwindowext
- guardcontext
- guardorchestrator
- guardoverrideaction
- guardverdict
- hackcontroller
- hackfaction
- hackmode
- hascontext
- hazarddetector
- hudwaypointtelemetry
- incidentrecord
- indoornavmesh
- is_corpus_solved
- k_a
- k_ctrl
- k_d
- k_rmb
- k_s
- k_shift
- k_space
- k_w
- key
- label
- landscape_route_to_corridor
- landscapeconfig
- linkcostfn
- live_player
- live_vitals
- live_weapon
- locomotionpolicy
- logicalsize
- manager
- mapstate
- max_combat_flick_rad
- minigameobservation
- modalaction
- modalobservation
- name
- narmer_mirror_coords
- narmernode
- narmersolverworker
- navmeshbakeconfig
- navv2pipeline
- navv2tickinput
- newshortcut
- nullifier_bubbles
- operator_avatars
- osstring
- parkourlinkkind
- parkourlinkpricer
- parkourlinkspec
- pi
- pick_shape_3d_filtered
- pickup_action_class
- plan_indoor_navmesh_with_pricer
- plan_replay
- pointerbutton
- policyadapter
- policyskillextension
- powersuit_class
- predictivearbiterinput
- predictiveinputarbiter
- project
- raycast_replay
- reachabilitycapabilities
- reachentry
- replayevent
- replays_root
- replaystore
- richtext
- rotate_hex_mask_cw
- scan_2
- scan_5
- scan_a
- scan_archwing_launcher
- scan_d
- scan_e
- scan_f
- scan_kdrive_launcher
- scan_r
- scan_s
- scan_shift
- scan_space
- scan_w
- scan_x
- scancode_for_key_name
- seek
- seekfrom
- sense
- sensedentity
- sha256
- shared
- shortcutstate
- size
- solve_corpus_board
- solve_grineer_step
- solve_narmer_step
- speedcalibrator
- start_as_start_dev_api
- stdio
- step_archwing_6dof
- stroke
- strokekind
- targetkind
- tascombat
- tasworldref
- telemetrysanitizer
- tilecoord
- toglibptr
- trysenderror
- uimodalstate
- unix_epoch
- vault_pitch_max_rad
- vault_pitch_min_rad
- vec2
- vehicle_archwing
- vehicle_kdrive
- vehiclekind
- vote_battle_norm
- vote_extract_norm
- weaponspec
- widgetext
- workerid
- world_file_name
- wf_autopilot/src/abilities.rs
- test_ability_probe.py
- wfs3_navmesh_bench.rs
- TasPhysics
- capture_screen_region
- ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease
- director/mod.rs
- evaluate_live_mission
- WfOffMeshLink
- start_planner_thread
- FakeProcess
- capture_with
- Process
- launcher_worker.rs
- types.rs
- nav_v2_arrival_tests.rs
- HudBadge.tsx
- Vec
- goal_router.rs
- ADR-0030: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)
- PresetFile
- tas_abilities_tests.rs
- WfCorridorPortal
- tas_arbiter.rs
- RgbaFrame
- local
- tas_arbiter_combat_tests.rs
- Identifier
- build_nav_v2_replay_records
- description
- MovementProfile
- ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 193 edges
2. `DynamicObstacle` - 64 edges
3. `Local3DPath` - 58 edges
4. `DecisionFrame` - 51 edges
5. `Process` - 45 edges
6. `ReachabilityTable` - 44 edges
7. `route_request()` - 43 edges
8. `plan_parkour_chain()` - 43 edges
9. `RgbaFrame` - 42 edges
10. `IndoorNavMesh` - 42 edges

## Surprising Connections (you probably didn't know these)
- `indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks()` --calls--> `plan_indoor_corridor()`  [INFERRED]
  apps/wf-bot/src/runtime/navmesh_worker.rs → crates/wf_spatial/src/navmesh/corridor.rs
- `build_esp_frame()` --calls--> `project()`  [INFERRED]
  apps/wf-bot/src/tas/dev_api.rs → crates/wf_mem/src/lib.rs
- `build_standalone_combat_directive_with()` --calls--> `angular_error_to_dir()`  [INFERRED]
  apps/wf-bot/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `build_standalone_combat_directive_with()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/wf-bot/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_arbiter_thread()` --calls--> `angular_error_to_dir()`  [INFERRED]
  apps/wf-bot/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs

## Import Cycles
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_mem/src/ability_reader.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/ability_reader.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`

## Communities (427 total, 222 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.08
Nodes (45): norm_xz_or(), ActiveClimb, ActiveDrop, ActiveStaticRecovery, compute_wall_separation_dir_xz(), constrain_to_forward_halfplane(), detect_drop_railing(), detect_popup_barrier_vault() (+37 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.12
Nodes (16): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+8 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.07
Nodes (55): execute_raycast(), BallisticProfileDto, CameraArbiterDto, cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), CtrlRequest, default_esp_max_dist_m(), default_layer(), DumpRequest (+47 more)

### Community 4 - "wayland.rs"
Cohesion: 0.20
Nodes (17): ApplicationWindow, gtk_window(), GtkLayerShellEdge, GtkLayerShellKeyboardMode, GtkLayerShellLayer, init_layer_surface(), layer_shell_supported(), listen_portal_shortcuts() (+9 more)

### Community 5 - "nav_v2_adapters_tests.rs"
Cohesion: 0.18
Nodes (21): corridorsegment, all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_binary_search_finds_exact_furthest_clear_chord_before_wall(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight() (+13 more)

### Community 6 - "ability_probe.py"
Cohesion: 0.07
Nodes (49): Process, _analyze_slot_diff(), BufferMem, capture_live_suit_mem(), decode_enc_f32(), _deref_handle(), diff_ability_snapshots(), is_necramech_hierarchy() (+41 more)

### Community 7 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 9 - "reader.rs"
Cohesion: 0.12
Nodes (21): categories(), client_region_array_scan_finds_shifted_slot_and_prefers_populated_region(), eye_fill_follows_camera_while_avatar_position_is_frozen(), faction_id_is_friendly_name(), is_friendly_faction_name(), ModuleEntry, pick_client_region_from_entries(), Point (+13 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.13
Nodes (38): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+30 more)

### Community 11 - "KeySequencer"
Cohesion: 0.19
Nodes (4): KeyPhase, KeySequencer, Option, Vec

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.08
Nodes (63): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+55 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.08
Nodes (36): collections, math, string, analyse(), common_type(), _contradicts(), _f(), field_name() (+28 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 16 - "dxz"
Cohesion: 0.16
Nodes (9): cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), find_forward_cave_portal(), HeightMapGrid, nominal_surface_y(), overhead_ceiling_clearance(), Option, terrain_sky_router_routes_3_2km_across_140m_ridge_and_avoids_cliffs_and_deep_lake(), TerrainSkyRouter (+1 more)

### Community 17 - "wf_mem/src/lib.rs"
Cohesion: 0.09
Nodes (34): aim_shim_as_aim, active_window(), classify_hitproxy_weakpoint_multiplier(), classify_skeleton_bones(), estimate_head_height(), find_game_window(), is_low_profile_enemy(), is_non_hostile_npc() (+26 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.11
Nodes (31): materialize_worker_script(), materialize_worker_script_keeps_cli_args_short_for_windows_create_process(), OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, PortauPaddleScan, Drop (+23 more)

### Community 19 - ".new"
Cohesion: 0.18
Nodes (14): append_dynamic_targets_emits_geometry_for_npcs_and_combat_target(), arc_probes_distinguish_ceiling_roll_and_bj_off_route(), GlRenderer, pick_at_screen_pos_hits_shape_and_misses_empty_space(), Context, Result, Self, String (+6 more)

### Community 20 - "ReachabilityTable"
Cohesion: 0.19
Nodes (12): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+4 more)

### Community 21 - "types.ts"
Cohesion: 0.07
Nodes (39): normalizeStateResponse(), LocomotionTab(), AbilitiesResponse, AbilitiesUpdateRequest, AbilityProfileDeleteResponse, AbilitySlotStateDto, defaultFrameAbilityToggles(), defaultLocomotionPolicy() (+31 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.17
Nodes (23): MoveMode, CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point() (+15 more)

### Community 24 - "sys_x11_linux.rs"
Cohesion: 0.17
Nodes (31): Atom, connection, active_window_id(), active_window_pid(), alive(), Candidate, client_rect(), dead() (+23 more)

### Community 25 - "UnifiedTasConfig"
Cohesion: 0.13
Nodes (24): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), parse_esp_toml_str(), Default, LocomotionPolicy (+16 more)

### Community 26 - "navmesh_triangulate_tests.rs"
Cohesion: 0.24
Nodes (18): triangulate_region(), assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform(), quat_y() (+10 more)

### Community 27 - "HazardDetector"
Cohesion: 0.17
Nodes (11): DoorApproachTrack, HazardDetector, HazardTickInput, polyline_intersects_hazard(), B, Option, Vec, seg_dist_xz() (+3 more)

### Community 28 - "SensedEntity"
Cohesion: 0.11
Nodes (29): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+21 more)

### Community 29 - "triangulate.rs"
Cohesion: 0.29
Nodes (31): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+23 more)

### Community 30 - "App.tsx"
Cohesion: 0.13
Nodes (42): buildDaemonBaseUrl(), deleteAbilityProfile(), fetchEspConfig(), fetchObjects(), fetchPortauState(), fetchPresets(), fetchRouteAudit(), fetchState() (+34 more)

### Community 31 - "corridor_dp.rs"
Cohesion: 0.14
Nodes (33): air_dist(), air_roll_ceiling_clear(), air_speed(), air_time_for_dist(), angle_between_xz(), bj_ceiling_clear(), chord_aligned(), CorridorDpPlan (+25 more)

### Community 32 - "ability_reader.rs"
Cohesion: 0.12
Nodes (42): AbilityBarSnapshot, AbilityOffsetResolution, AbilityOffsets, AbilityOffsetSource, build_synthetic_ability_pe(), decodes_lua_sso_cpp_timers_cooldowns_and_channeled_slots(), decodes_necramech_archwing_and_two_slot_operator_forms(), default_offsets_are_verified_and_zero_offsets_fail_closed() (+34 more)

### Community 33 - "Warframe Tools"
Cohesion: 0.22
Nodes (8): 1. Модель мира и геометрия, 2. Навигация и поиск пути (`Nav v2`, слои 1–2), 3. Архитектура воркеров, безопасности и оркестрации, 4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4), 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, 7. Платформа, Warframe Tools

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.11
Nodes (36): IndoorCorridorQuery, plan_indoor_corridor(), Option, plan_indoor_navmesh(), clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata(), corner_start_separation_rejects_wall_clipping_sep(), cross_tile_wall_hop_shaft_attaches_to_start_tile_across_20m_tile_seam(), FakeBackend (+28 more)

### Community 35 - "IndoorNavMesh"
Cohesion: 0.08
Nodes (21): cell, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, ParkourLinkPricer (+13 more)

### Community 37 - "vitals.rs"
Cohesion: 0.10
Nodes (48): active_behavior_uses_charges(), CipherOp, decode_enc_f32(), decode_enc_i32(), decode_enc_i32_with_cipher(), decode_enc_u16(), deref_handle(), find_shadow_op16() (+40 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "ffi.rs"
Cohesion: 0.08
Nodes (31): c_void, bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData (+23 more)

### Community 40 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (22): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+14 more)

### Community 41 - "input_lease.rs"
Cohesion: 0.11
Nodes (14): InputBackend, InputLeaseManager, KeyIn, MockBackend, MockEvent, MouseIn, RawIn, Option (+6 more)

### Community 42 - "Card"
Cohesion: 0.15
Nodes (15): hash_portau_scan(), benchmark_known_deck_dominates_expectiminimax(), Card, deal_random_game(), draw_random_card(), draw_specific(), play_match(), PortauDeckTracker (+7 more)

### Community 43 - "ui_vision.rs"
Cohesion: 0.11
Nodes (38): box_at(), analyze_modal_frame(), classify_incarnon_reticle(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), detect_incarnon_full_charge(), detect_incarnon_full_charge_distinguishes_full_active_partial_red_glow_and_flash() (+30 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "String"
Cohesion: 0.33
Nodes (5): chase_atom(), hold_atom(), Into, Self, String

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 47 - "GoalRouter"
Cohesion: 0.11
Nodes (8): CorridorRebuildEvent, GoalRouter, RebuildEventCounts, Default, Option, Self, Vec, TelemetrySanitizer

### Community 48 - "InteractiveBarrier"
Cohesion: 0.13
Nodes (19): TraceSample, binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), Fn, Option, Path, Result, Self, String (+11 more)

### Community 50 - "PredictiveInputArbiter"
Cohesion: 0.16
Nodes (10): FlatInputOwner, is_impulse_aligned(), nonzero_dir3(), PredictiveArbiterInput, PredictiveArbiterOutput, PredictiveInputArbiter, Option, Self (+2 more)

### Community 51 - "TacticalSkillExecutor"
Cohesion: 0.11
Nodes (22): AheadWindow, compensate_dj_momentum(), compute_look_and_preturn(), curb_hop_cell(), CurbHopLock, detect_curb_step(), dir3_from_xz_pitch(), dot2() (+14 more)

### Community 52 - "modal_worker.rs"
Cohesion: 0.10
Nodes (27): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+19 more)

### Community 53 - "replay.rs"
Cohesion: 0.08
Nodes (67): BufWriter, aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry() (+59 more)

### Community 55 - "SkillContext"
Cohesion: 0.16
Nodes (16): ArrivalDecision, ArrivalInput, ArrivalTargetKind, detect_approach_curb(), effective_interact_radius(), finite3(), horizontal_wall_blocked(), norm3_or() (+8 more)

### Community 58 - "engine.rs"
Cohesion: 0.07
Nodes (25): capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), default_tas_config_disables_operator_and_uses_universal_parkour(), downed_capture_target_during_interact_objective_suppresses_combat(), incarnon_controller_triggers_instantly_and_pauses_all_actions_until_transform_finishes(), is_priority_enemy(), is_priority_kill_marker(), live_aim_tracks_posture_without_velocity_lead_and_drops_dead() (+17 more)

### Community 59 - "pipeline.rs"
Cohesion: 0.10
Nodes (26): camera_basis_from_matrix, bisect_zero(), ImpactPrediction, ImpulseKind, ImpulseObservation, LintelConstraint, ParabolicTubeOutcome, predict_impact_point() (+18 more)

### Community 61 - "ControlPanel.tsx"
Cohesion: 0.07
Nodes (57): ControlPanel(), ControlPanelProps, FLAT_TABS, NAV_GROUPS, NavGroupDef, NavTabDef, HudBadgeProps, CardsIcon() (+49 more)

### Community 62 - "eelog.rs"
Cohesion: 0.07
Nodes (44): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), dispatch_cinematic_skip_key(), eelog_path(), EeLogEvent, EeLogParser, EeLogSession, EeLogState (+36 more)

### Community 63 - "abilities_store.rs"
Cohesion: 0.07
Nodes (62): config_lock(), config_path(), current_config(), default_state(), delete_profile(), flush_to_disk(), global_store_accessors_persist_and_publish_state(), init_from_disk() (+54 more)

### Community 65 - "DirectorObservation"
Cohesion: 0.24
Nodes (11): DirectorConfig, DirectorObservation, interact_atom(), MissionDirector, nearest(), RawAtom, Default, F (+3 more)

### Community 66 - "permissions"
Cohesion: 0.12
Nodes (15): description, identifier, permissions, $schema, windows, core:default, core:window:allow-hide, core:window:allow-set-ignore-cursor-events (+7 more)

### Community 67 - "Geometry"
Cohesion: 0.13
Nodes (45): plan_navmesh_with_boxes(), shortcut_flight_3d(), NavV2TickInput, BandNode, build_segment_metadata(), build_segment_metadata_cached(), collect_blocking_dynamics(), crouch_corridor_sweep() (+37 more)

### Community 68 - "workers.rs"
Cohesion: 0.05
Nodes (23): GuardContext, GuardOrchestrator, GuardWorker, Box, Default, Self, Send, Sync (+15 more)

### Community 69 - "resolve_vitals_offsets_from_pe_bytes"
Cohesion: 0.19
Nodes (26): resolve_ability_offsets_from_pe_bytes(), resolves_all_14_offsets_from_real_warframe_exe(), collect_rip_lea_xrefs(), find_exact_cstr_rvas(), find_pe_section(), find_pe_section_slice(), find_unique_cstr_rva(), i32_le() (+18 more)

### Community 70 - "ability_controller_tests.rs"
Cohesion: 0.09
Nodes (51): CastGesture, AbilityCastCommand, AbilityController, AbilityTickInput, AbilityTickOutput, has_enough_energy(), ModeKind, on_cooldown() (+43 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.10
Nodes (23): argparse, ctypes, ctypes_wintypes, sys, classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos() (+15 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.14
Nodes (24): hashlib, memoryview, _collect_rip_lea_xrefs(), _find_exact_cstr_rvas(), _find_unique_cstr_rva(), _longest_anchor(), parse_pattern(), parse_pe_sections() (+16 more)

### Community 73 - "nav_v2_executor_tests.rs"
Cohesion: 0.16
Nodes (21): ahead_window_capsule_sweep_blocks_tall_pillar_and_popup_barrier_but_allows_door_leaf(), ahead_window_compute_with_hint_prevents_multifloor_loop_jump_and_falls_back_off_corridor(), ahead_window_detects_l_corner_post_corner_chord_and_signed_lateral_err(), ahead_window_stops_straight_clear_at_low_vent_narrow_width_parkour_edge_and_stop_goal(), air_chain_brakes_high_speed_wall_slam_even_with_air_jump_remaining(), air_chain_brakes_with_aim_glide_counter_wasd_on_wall_hit_or_fast_stop_goal(), build_parkour_chain_corridor(), build_wide_l_corridor() (+13 more)

### Community 74 - "Shared"
Cohesion: 0.15
Nodes (24): global_input_lease(), Mutex, build_esp_frame(), build_objects(), build_route(), build_state(), build_world(), execute_input() (+16 more)

### Community 75 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.12
Nodes (24): seg_walk(), guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_closed_loop_prediction_brakes_on_overshoot_and_fires_dj_or_air_roll_when_short(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top() (+16 more)

### Community 76 - "replay_3d.rs"
Cohesion: 0.10
Nodes (53): add3(), append_player_geometry(), append_ribbon_segment(), append_world_dynamic_obstacles(), build_level_buffers(), camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), CameraMode, ceiling_cut_filters_geometry_above_player_plus_height() (+45 more)

### Community 77 - "build_full_fixture"
Cohesion: 0.26
Nodes (9): build_full_fixture(), delegation_flags_and_wrong_typeinfo_skip_fields_safely(), FakeMem, read_active_form_energy_follows_delegation_handle_when_delegated(), read_active_form_energy_supports_delegated_suits_and_validates_shadow(), read_active_incarnon_decodes_ready_switching_active_and_holstered(), HashMap, Self (+1 more)

### Community 78 - "capability_reader.rs"
Cohesion: 0.06
Nodes (64): parse_toggle_abilities_hotkey(), avatar_form_from_vehicle(), cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker() (+56 more)

### Community 79 - "wf-bot/src/main.rs"
Cohesion: 0.13
Nodes (18): cli_arg_value(), cli_has_flag(), install_panic_hook(), install_shutdown_handlers(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, key_down(), main() (+10 more)

### Community 80 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (25): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings (+17 more)

### Community 82 - "nav_v2_pipeline_tests.rs"
Cohesion: 0.18
Nodes (19): abilitybuildparams, PredictiveArbiterInput<'static>, Default, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), combat_owns_camera_never_poisons_impulse_calibrator_with_ghost_samples(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter() (+11 more)

### Community 83 - "Iso"
Cohesion: 0.29
Nodes (11): Iso, assert_vec3_near(), build_floor_into(), clearance_gradient_xz_points_strictly_away_from_nearest_wall_in_narrow_corridor(), closest_point_and_normal_exact_for_box_sphere_and_capsule(), closest_point_and_normal_exact_for_convex_mesh_and_height(), multistory_3d_bvh_isolates_stacked_floors_and_matches_single_floor_reference(), Option (+3 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.20
Nodes (4): InputLeaseManager<B>, Duration, Instant, InputLeaseOwner

### Community 87 - "overlay.rs"
Cohesion: 0.13
Nodes (28): apply_overlay_mode(), clamp_panel_size(), exclude_window_from_capture(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), register_toggle_shortcut() (+20 more)

### Community 88 - "String"
Cohesion: 0.21
Nodes (23): active_preset(), append_ocr_log(), delete_preset_in(), execute_reload(), list_presets_in(), load_preset_in(), ocr_logging_writes_png_and_appends_ok_and_error_jsonl_records(), ocr_triplet_names() (+15 more)

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.12
Nodes (26): cmath, wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at() (+18 more)

### Community 90 - "WfSolidBox"
Cohesion: 0.14
Nodes (20): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_polymesh_build_tile_data(), WfSolidBox, aabb_hi, aabb_lo (+12 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.16
Nodes (6): capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract(), interactivebarrierkind

### Community 93 - "NavV2Pipeline"
Cohesion: 0.09
Nodes (10): CompositeNavV2Extension, CompositeNavV2Extension<'a, 'b>, dp_step_reason(), min_dist_xz_to_polyline(), NavV2Pipeline, Default, Option, Self (+2 more)

### Community 94 - "tauri.conf.json"
Cohesion: 0.12
Nodes (16): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+8 more)

### Community 95 - "dev_api.rs"
Cohesion: 0.08
Nodes (37): apply_ctrl(), build_trace_events(), build_trace_report(), build_trace_summary(), configured_port(), execute_run(), format_http_response(), handle_client() (+29 more)

### Community 96 - "PortauState"
Cohesion: 0.21
Nodes (27): alphabeta(), compressed_draw_buckets(), encode_canon_move(), eval_move_in_tree(), eval_root_move(), eval_swap_all_sampled(), evaluate_leaf(), evaluate_state() (+19 more)

### Community 97 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 99 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 100 - "ReplayApp"
Cohesion: 0.13
Nodes (20): App, apply_theme(), inspected_key(), ReplayApp, Context, Instant, Option, PathBuf (+12 more)

### Community 101 - "uinput_linux.rs"
Cohesion: 0.11
Nodes (24): key_to_scancode(), char_events(), char_key(), cursor_events(), every_printable_ascii_char_types_on_the_us_layout(), ioc(), key_events(), letter_key() (+16 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.10
Nodes (45): Any, _box_color(), _emit(), _handle_portau_request(), _handle_request(), _init_en_engine(), _init_engine(), _load_font() (+37 more)

### Community 103 - "plan_parkour_chain"
Cohesion: 0.27
Nodes (16): plan_parkour_chain(), project_onto_seg(), calibrated_35ms_model_90deg_tight_corner_at_12m_schedules_pre_corner_ground_roll(), calibrated_35ms_model_90deg_wide_corner_at_12m_redirects_with_double_jump_not_wall_slam(), degenerate_and_empty_paths_return_none(), full_45m_solve_is_deterministic_and_under_budget(), low_doorway_lintel_at_4m_selects_ground_roll_then_bullet_jump_air_roll(), low_doorway_segment_metadata_selects_ground_roll_then_bullet_jump_air_roll() (+8 more)

### Community 105 - "capture.rs"
Cohesion: 0.07
Nodes (41): bgra_to_rgba(), bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_area(), capture_area_wire_format_matches_kwin_signature(), capture_body(), capture_client_roi() (+33 more)

### Community 107 - "PhysicsModel"
Cohesion: 0.15
Nodes (9): ImpulseCalibrator, Self, corner_speed_cap(), ground_step_time(), AlwaysClearChecker, LCornerWallChecker, LintelArcChecker, PhysicsModel (+1 more)

### Community 108 - "R"
Cohesion: 0.16
Nodes (15): all_types(), client_rect(), game_window(), live_dynamic_masks(), live_enemies(), live_geometry(), live_linux_attach(), live_snapshot() (+7 more)

### Community 109 - "definitions"
Cohesion: 0.13
Nodes (15): definitions, Identifier, Number, PermissionEntry, Target, Value, oneOf, anyOf (+7 more)

### Community 111 - "build_hud_fixture"
Cohesion: 0.26
Nodes (10): accepts_powersuit_ability_subclasses_via_typeinfo_inheritance(), build_hud_fixture(), decodes_heap_sso_timer_and_mm_ss_format(), fails_closed_on_bad_vtable_nan_negative_absurd_time_or_bad_bool(), FakeMem, falls_back_to_owner_hud_slot_0xa0_when_primary_0xb0_is_null_handle(), FixtureAddrs, HashMap (+2 more)

### Community 112 - "definitions"
Cohesion: 0.15
Nodes (13): definitions, Number, PermissionEntry, Target, Value, anyOf, description, anyOf (+5 more)

### Community 113 - "InterfaceTabs.tsx"
Cohesion: 0.16
Nodes (15): RefreshIcon(), CARD_OPTIONS, ConsoleHackTab(), formatMoveBadge(), HACK_MODES, MinigamesTab(), MinigamesTabProps, nextSlotState() (+7 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.25
Nodes (19): Exception, _active_rvas(), capture(), export_catalog(), find_warframe_pid(), header(), main(), ProcessEntry32W (+11 more)

### Community 116 - "properties"
Cohesion: 0.17
Nodes (12): properties, description, type, array, null, description, type, identifier (+4 more)

### Community 117 - "Option"
Cohesion: 0.20
Nodes (22): AbilityStepParams, build_no_locomotion_directive(), build_no_locomotion_directive_with(), build_standalone_combat_directive(), build_standalone_combat_directive_with(), dead_tracked_addr(), NoLocomotionTickInput, parse_hack_mode() (+14 more)

### Community 118 - "Option"
Cohesion: 0.20
Nodes (20): AvatarTracker, bounds_center_or_pos(), camera_axes(), decoration_is_damageable(), enemy_is_allied(), enemy_is_damageable(), eye_from_matrix(), EyeFill (+12 more)

### Community 119 - "funnel_elastic_band_tests.rs"
Cohesion: 0.23
Nodes (12): audit_corridor_clips(), point_in_aabb(), Vec, seg_hits_aabb(), longest_uninterrupted_straight_run(), make_portal(), max_turn_angle(), narrow_doorway_low_vent_and_offmesh_link_anchors_stay_centered_and_exact() (+4 more)

### Community 122 - "ioctl"
Cohesion: 0.29
Nodes (10): ioctl(), ioctl_value(), live_uinput_device_appears(), c_int, Result, Self, String, T (+2 more)

### Community 123 - "SigScannerTests"
Cohesion: 0.27
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with .text and .rdata sections for read-…, SigScannerTests

### Community 124 - "SCurveCameraArbiter"
Cohesion: 0.13
Nodes (7): CursorModeStepOutput, Default, Option, Self, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 125 - "TileCoord"
Cohesion: 0.06
Nodes (55): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+47 more)

### Community 126 - "properties"
Cohesion: 0.15
Nodes (13): properties, default, description, type, array, null, description, type (+5 more)

### Community 127 - "wf_autopilot/src/portau.rs"
Cohesion: 0.23
Nodes (16): benchmark_1000_games_crushes_greedy_and_beats_tactical_1ply(), infer_remaining_deck(), joker_steal_gives_zero_points_replaces_card_and_switches_turn(), known_deck_double_swap_digs_two_cards_deep_to_win(), known_deck_search_swaps_into_top_joker_and_blocks_reswap_via_fresh_mask(), known_deck_triple_swap_dig_and_duplicate_rank_dominance(), Default, Instant (+8 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.24
Nodes (5): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately(), instant, size_of

### Community 129 - "RcGuard"
Cohesion: 0.14
Nodes (13): compute_clearance_opening_mask(), RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield (+5 more)

### Community 130 - "AsyncReplayWriter"
Cohesion: 0.06
Nodes (38): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+30 more)

### Community 131 - "wf_spatial/src/physics.rs"
Cohesion: 0.28
Nodes (8): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), Option, Self

### Community 132 - "WfQueryFilter"
Cohesion: 0.14
Nodes (18): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+10 more)

### Community 133 - "minigames.rs"
Cohesion: 0.06
Nodes (55): angular_diff_rad(), CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker (+47 more)

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.10
Nodes (19): WfBorderEdge, a, b, outward_xz, poly_ref, WfDynamicCostBox, cost_mult, hi (+11 more)

### Community 136 - "SpatialFailureMemory"
Cohesion: 0.13
Nodes (6): FailureCluster, FailureEscalation, FailureReason, Self, SpatialFailureMemory, DynamicCostBox

### Community 137 - "sys_input_linux.rs"
Cohesion: 0.05
Nodes (55): asrawfd, device_bitmap(), Devices, evdev_to_vk(), event_paths(), eviocgkey(), global_bitmap(), live_device_bitmap_reads_evdev_nodes() (+47 more)

### Community 138 - "adapters.rs"
Cohesion: 0.08
Nodes (32): AbilityTrigger, any_frame_ability_allowed(), binary_search_furthest_clear(), binary_search_furthest_clear_matches_linear_in_log_n_probes(), ChordProbe, flight_capsule_clear(), FlightFollowCorridor, FlightFollowDecision (+24 more)

### Community 139 - "super"
Cohesion: 0.17
Nodes (10): lookup_alias(), Option, blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option (+2 more)

### Community 140 - "EspConfigDto"
Cohesion: 0.22
Nodes (10): apply_esp_config_patch(), current_esp_config(), esp_config(), persist_all_settings_and_reload_toml_round_trip(), set_esp_config(), try_current_esp_config(), EspConfigDto, Default (+2 more)

### Community 141 - ".with_backend"
Cohesion: 0.23
Nodes (9): focus_guard_immediately_aborts_highest_other_owner(), InputLeaseManager<PlatformInputBackend>, prime_platform_device(), priority_preemption_releases_all_keys_on_owner_switch(), B, Default, Self, send_mouse_move_rel_only_for_current_owner() (+1 more)

### Community 142 - "EspCanvas.tsx"
Cohesion: 0.18
Nodes (17): DEFAULT_DAEMON_PORT, fetchEspFrame(), drawEspFrame(), drawPortauHint(), EspCanvas(), hintColor(), itemColor(), RARITY_COLORS (+9 more)

### Community 143 - "Domain Docs"
Cohesion: 0.40
Nodes (4): Before exploring, read these, Domain Docs, Layout, Vocabulary and ADR alignment

### Community 145 - "live.rs"
Cohesion: 0.07
Nodes (83): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+75 more)

### Community 146 - "plan_indoor_navmesh_with_dynamics"
Cohesion: 0.29
Nodes (11): d3(), build_dynamic_cost_boxes(), center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh_with_dynamics(), plan_indoor_navmesh_with_pricer(), B, Option (+3 more)

### Community 147 - "Handoff: кросс-платформенная поддержка Linux + Wayland + KDE"
Cohesion: 0.18
Nodes (11): 1. Состояние одной страницей, 2.1. Фаза 5 — калибровка и живые прогоны (нужно явное согласие владельца: автопилот сам играет на его аккаунте), 2.2. Фаза 6 — `wf-overlay` под Wayland, 2.3. Открытые вопросы, 2.4. Осознанно не сделано, 2. Что осталось сделать, 4. Правила, которые нельзя нарушать, 5. Ошибки, которые поймал только живой запуск (+3 more)

### Community 148 - "webviews"
Cohesion: 0.20
Nodes (10): type, webviews, windows, items, description, items, type, description (+2 more)

### Community 149 - "webviews"
Cohesion: 0.20
Nodes (10): type, webviews, windows, items, description, items, type, description (+2 more)

### Community 150 - "root_cause.rs"
Cohesion: 0.20
Nodes (11): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+3 more)

### Community 151 - "landscape/mod.rs"
Cohesion: 0.09
Nodes (26): binaryheap, AStarNode, build_synthetic_4km_landscape(), CaveTransitionDetector, detect_world_topology(), GroundTrack, has_terrain_heightfield(), inv_scale_point() (+18 more)

### Community 152 - "Decision"
Cohesion: 0.20
Nodes (10): Decision, Критерии проверки каждой фазы, План внедрения, Правила для кода (действуют с Фазы 1), Правило доступа к игре (незаметность), Реестр платформенных заглушек после Фазы 4, Что сделано в Фазе 3, Что сделано в Фазе 4 (+2 more)

### Community 153 - "CapabilityRemote"
Cohesion: 0.22
Nodes (9): description, properties, required, type, CapabilityRemote, urls, urls, description (+1 more)

### Community 154 - "PortauStateDto"
Cohesion: 0.16
Nodes (19): build_esp_hint(), dto_to_slot(), format_forecast_step_dto(), slot_to_dto(), portau_state_and_requests_roundtrip(), PortauEspHintDto, PortauForecastStepDto, PortauMode (+11 more)

### Community 155 - "Local3DPath"
Cohesion: 0.27
Nodes (18): angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, first_nonzero_dir_xz(), geom_turn_angle(), initial_corridor_dir_xz(), norm_xz() (+10 more)

### Community 156 - "replay_geo.rs"
Cohesion: 0.28
Nodes (12): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+4 more)

### Community 157 - "WorldBarrierWorker"
Cohesion: 0.16
Nodes (8): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker, RespawnPit

### Community 158 - "offmesh_links.rs"
Cohesion: 0.38
Nodes (13): aerial_caps(), ceiling_y(), classify_and_verify(), combo_risk_margin_s(), price_aerial(), price_parkour_link(), resolve_launch_pitch(), Option (+5 more)

### Community 159 - "permissions"
Cohesion: 0.29
Nodes (7): $ref, description, items, type, uniqueItems, items, permissions

### Community 160 - "AgentState"
Cohesion: 0.23
Nodes (5): predicts_air_wall_hit(), AgentState, Default, Self, SpeedCalibrator

### Community 161 - "permissions"
Cohesion: 0.29
Nodes (7): $ref, description, items, type, uniqueItems, items, permissions

### Community 162 - "ARCHITECTURE.md"
Cohesion: 0.38
Nodes (3): ADR-0024: Indoor NavMesh (Recast/Detour) и Parkour Off-Mesh Link в закрытых миссиях, Consequences, Considered Options

### Community 163 - "Capability"
Cohesion: 0.33
Nodes (6): description, required, type, Capability, identifier, permissions

### Community 164 - "portau_worker.rs"
Cohesion: 0.12
Nodes (22): aim, capture_live_frame(), format_move_dto(), PortauInner, PortauRuntime, recompute_solution(), rematch_click_respects_initial_delay_cooldown_and_reset(), Arc (+14 more)

### Community 165 - "Capability"
Cohesion: 0.33
Nodes (6): description, required, type, Capability, identifier, permissions

### Community 166 - "api.ts"
Cohesion: 0.11
Nodes (35): finiteNumber(), HOLD_MAX_MS, HOLD_MIN_MS, normalizeAbilityProfile(), normalizeAbilityRuleMode(), normalizeAbilitySlotRule(), normalizeAbilitySlotState(), normalizeAbilitySlotTelemetry() (+27 more)

### Community 167 - "nav_v2_world_tests.rs"
Cohesion: 0.16
Nodes (8): build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected(), respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only(), tick_input(), updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh(), reachabilitytable

### Community 169 - "desktop-schema.json"
Cohesion: 0.40
Nodes (4): anyOf, description, $schema, title

### Community 170 - "CapabilityRemote"
Cohesion: 0.22
Nodes (9): description, properties, required, type, CapabilityRemote, urls, urls, description (+1 more)

### Community 171 - "windows-schema.json"
Cohesion: 0.40
Nodes (4): anyOf, description, $schema, title

### Community 172 - "physx.rs"
Cohesion: 0.06
Nodes (68): blocks_movement(), is_visual_static(), Item, xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray() (+60 more)

### Community 173 - "ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment)"
Cohesion: 0.50
Nodes (3): ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment), Consequences, Considered Options

### Community 174 - "PxPerRadCalibrator"
Cohesion: 0.33
Nodes (3): PxPerRadCalibrator, Default, Self

### Community 176 - "ADR-0031: Автономная подсистема способностей на чтении памяти (`Ability System`)"
Cohesion: 0.33
Nodes (5): ADR-0031: Автономная подсистема способностей на чтении памяти (`Ability System`), Consequences, Considered Options, Context, Decision

### Community 177 - "recast_ffi_tests.rs"
Cohesion: 0.26
Nodes (8): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent(), physicsmodel

### Community 178 - "generate_parkour_links"
Cohesion: 0.20
Nodes (15): BorderSample, generate_parkour_links(), quant_cm(), Vec, sample_borders(), stable_link_id(), balcony_with_railing_generates_climb_and_rejects_low_ceiling(), chasm_generates_gap_leap_and_flat_floor_does_not() (+7 more)

### Community 179 - "ADR-0032: Солвер мини-игры Portau на экранном CV и раздел «Интерфейс» в WF Overlay"
Cohesion: 0.33
Nodes (5): ADR-0032: Солвер мини-игры Portau на экранном CV и раздел «Интерфейс» в WF Overlay, Consequences, Considered Options, Context, Decision

### Community 180 - ".read"
Cohesion: 0.24
Nodes (11): capture_visual_static(), finite(), read_door_box(), read_visual_static(), refresh_geometry(), AtomicBool, Duration, MeshCache (+3 more)

### Community 181 - "ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target)"
Cohesion: 0.50
Nodes (4): ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target), Контекст, Последствия, Решение

### Community 183 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.33
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 186 - "WfTilePolyMesh"
Cohesion: 0.17
Nodes (11): wf_free_tile_polymesh(), WfTilePolyMesh, agent_height_m, agent_max_climb_m, agent_radius_m, ch, cs, dmesh (+3 more)

### Community 188 - "String"
Cohesion: 0.18
Nodes (17): current_or_last_replay_id(), ExportWorldJob, locomotion_toml_save_and_load_roundtrip_preserves_other_keys(), planner_panic_guard_finalizes_replay_and_flags_panic(), LocomotionPolicy, Path, PathBuf, Result (+9 more)

### Community 191 - "AbilityBuildParams"
Cohesion: 0.27
Nodes (5): AbilityBuildParams, Default, Self, should_cancel_gauss_rush(), Self

### Community 193 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 195 - "3. Как проверять"
Cohesion: 0.33
Nodes (6): 3.1. Тулчейн, 3.2. Перед каждым коммитом, 3.3. Живые тесты (`--ignored`), 3.4. Демон на Linux, 3.5. `wf-overlay`, 3. Как проверять

### Community 196 - "ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека"
Cohesion: 0.40
Nodes (5): ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека, Consequences, Considered Options, Context, Decision

### Community 203 - "local"
Cohesion: 0.50
Nodes (4): default, description, type, local

### Community 204 - "Option"
Cohesion: 0.22
Nodes (9): AbilitiesPatchRequest, audit_route_3d(), EspConfigPatch, OcrLogEntry, pt_aabb_dist(), AbilityProfile, Option, Vec (+1 more)

### Community 205 - "ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision"
Cohesion: 0.50
Nodes (3): ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision, Consequences, Considered Options

### Community 206 - "ADR-0027: Corridor Maneuver Plan и Action Safety Tube"
Cohesion: 0.50
Nodes (3): ADR-0027: Corridor Maneuver Plan и Action Safety Tube, Consequences, Considered Options

### Community 395 - "wf_autopilot/src/abilities.rs"
Cohesion: 0.11
Nodes (5): DesyncCorrection, DesyncObserver, Option, step_kdrive_turn(), wrap_pi()

### Community 396 - "test_ability_probe.py"
Cohesion: 0.08
Nodes (21): datetime, json, pathlib, re, struct, tempfile, classes_from_snapshot(), code() (+13 more)

### Community 397 - "wfs3_navmesh_bench.rs"
Cohesion: 0.18
Nodes (21): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), pricer_without_wall_hop(), print_stats_row() (+13 more)

### Community 398 - "TasPhysics"
Cohesion: 0.23
Nodes (11): clear_los_range_m(), step_archwing_6dof(), norm2(), norm3(), Default, Option, Vec, seg_aabb_hit() (+3 more)

### Community 399 - "capture_screen_region"
Cohesion: 0.32
Nodes (5): capture_screen_region(), live_kwin_capture_screen_corner(), rgba_frame_to_rgb_image_preserves_channels(), RgbImage, String

### Community 400 - "ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease"
Cohesion: 0.50
Nodes (3): ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences, Considered Options

### Community 401 - "director/mod.rs"
Cohesion: 0.36
Nodes (7): bounty_tier_slot_norm(), DirectorDecision, ModalAction, PartialEq, TypedMissionFlags, InteractGate, open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue()

### Community 402 - "evaluate_live_mission"
Cohesion: 0.14
Nodes (9): evaluate_live_mission(), IncarnonController, IncarnonPhase, IncarnonStepOutput, infer_carry_kind(), LiveMissionEval, Default, Self (+1 more)

### Community 403 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 404 - "start_planner_thread"
Cohesion: 0.12
Nodes (26): AbilityDispatch, derive_ability_guard_gate(), derive_ability_guard_gate_blocks_safety_guards_modals_lease_incarnon_and_kdrive(), directive_slot(), EngineHandles, incarnon_memory_needs_pause(), key_down(), map_weapon_state() (+18 more)

### Community 406 - "capture_with"
Cohesion: 0.33
Nodes (18): Name, build_frame(), build_frame_with(), Capture, capture_with(), describe(), Entry, Frame (+10 more)

### Community 407 - "Process"
Cohesion: 0.28
Nodes (15): Self, SkeletonOffsets, header(), Process, read_avatar_animated_pose(), read_avatar_bone_fast(), read_bone_world(), read_intern_string() (+7 more)

### Community 408 - "launcher_worker.rs"
Cohesion: 0.15
Nodes (15): classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result (+7 more)

### Community 409 - "types.rs"
Cohesion: 0.38
Nodes (6): NavMeshDebugSnapshot, NavMeshPoly, NavMeshQueryBackend, Send, Sync, Vec

### Community 410 - "nav_v2_arrival_tests.rs"
Cohesion: 0.33
Nodes (14): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), extraction_pad_sweeps_after_3s_motionless_hold(), extraction_pad_walks_inward_from_1_9m_and_runs_monotonic_expanding_spiral_without_reset(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals() (+6 more)

### Community 412 - "Vec"
Cohesion: 0.23
Nodes (23): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets(), append_inspected_highlight() (+15 more)

### Community 413 - "goal_router.rs"
Cohesion: 0.19
Nodes (18): direct_fallback_path(), exp_binary_search_furthest(), exp_binary_search_furthest_matches_linear_in_o_log_jump_probes(), finite3(), GoalRouteInput, GoalRouteUpdate, has_unconsidered_hazard_on_remaining(), lerp3() (+10 more)

### Community 414 - "ADR-0030: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton)"
Cohesion: 0.33
Nodes (4): ADR-0030: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton), Consequences, Considered Options, Context

### Community 415 - "PresetFile"
Cohesion: 0.20
Nodes (12): AbilitiesDeleteResponse, AbilitiesMutationResponse, AbilitiesResponse, apply_tune_patch(), build_tune_map(), PresetFile, AbilitySystemConfig, AbilitySystemStateDto (+4 more)

### Community 416 - "tas_abilities_tests.rs"
Cohesion: 0.46
Nodes (7): box_tris(), corridor_geom(), floor_quad(), Vec, titania_razorwing_capsule_and_desync_observer(), volt_speed_gauss_rush_and_open_world_vehicle_kinematics(), wukong_cloud_walker_ghost_flight_and_combat_filtering()

### Community 417 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 418 - "tas_arbiter.rs"
Cohesion: 0.22
Nodes (8): sample_camera_kinematics(), sample_camera_kinematics_has_zero_spike_after_reset(), angular_error_to_dir(), ArbiterTelemetry, camera_basis_from_matrix(), CameraBasis, FlickState, TasInputFrame

### Community 419 - "RgbaFrame"
Cohesion: 0.14
Nodes (25): find_warframe_window(), RgbaFrame, Option, screen_rect(), annotate_debug_rois(), count_red_glow(), detect_portau_visual(), draw_box() (+17 more)

### Community 420 - "local"
Cohesion: 0.50
Nodes (4): default, description, type, local

### Community 421 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.14
Nodes (11): box_tris(), combat_does_not_shoot_through_balcony_fence_in_coll_geom(), combat_priority_and_non_weapon_mode_suppression(), crawling_enemy_occluded_head_falls_back_to_animated_torso_not_standing_height(), Vec, weakpoint_only_aims_at_max_multiplier_and_never_falls_back_to_body(), box_tris(), floor_quad() (+3 more)

### Community 422 - "Identifier"
Cohesion: 0.40
Nodes (5): Identifier, description, oneOf, type, identifier

### Community 423 - "build_nav_v2_replay_records"
Cohesion: 0.25
Nodes (9): build_nav_v2_replay_records(), build_scene_dump(), collect_dynamic_targets(), nav_v2_bj_reject(), Vec, wfs3_replay_round_trip_from_nav_v2_output(), NavV2TickOutput, Vec (+1 more)

### Community 424 - "description"
Cohesion: 0.50
Nodes (4): default, description, type, description

### Community 425 - "MovementProfile"
Cohesion: 0.29
Nodes (3): parse_profile(), profile_label(), MovementProfile

### Community 426 - "ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam"
Cohesion: 0.50
Nodes (3): ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam, Consequences, Considered Options

## Knowledge Gaps
- **382 isolated node(s):** `$schema`, `identifier`, `description`, `main`, `esp` (+377 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **222 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `vertical_recovery.rs`, `nav_v2_adapters_tests.rs`, `adapters.rs`, `geometry_audit.rs`, `wfs3_navmesh_bench.rs`, `TasPhysics`, `dxz`, `plan_indoor_navmesh_with_dynamics`, `tas_combat.rs`, `landscape/mod.rs`, `nav_v2_arrival_tests.rs`, `Local3DPath`, `navmesh_triangulate_tests.rs`, `goal_router.rs`, `offmesh_links.rs`, `triangulate.rs`, `AgentState`, `tas_abilities_tests.rs`, `indoor_navmesh_router_tests.rs`, `IndoorNavMesh`, `nav_v2_world_tests.rs`, `physx.rs`, `GoalRouter`, `generate_parkour_links`, `TacticalSkillExecutor`, `SkillContext`, `pipeline.rs`, `nav_v2_executor_tests.rs`, `Option`, `replay_3d.rs`, `navmesh_overlay.rs`, `nav_v2_pipeline_tests.rs`, `Iso`, `Option`, `funnel_elastic_band_tests.rs`, `TileCoord`?**
  _High betweenness centrality (0.063) - this node is a cross-community bridge._
- **Why does `step_no_locomotion_tick()` connect `start_planner_thread` to `workers.rs`, `ability_controller_tests.rs`, `Shared`, `Option`, `engine.rs`, `String`?**
  _High betweenness centrality (0.025) - this node is a cross-community bridge._
- **Why does `AbilityController` connect `ability_controller_tests.rs` to `start_planner_thread`?**
  _High betweenness centrality (0.023) - this node is a cross-community bridge._
- **What connects `$schema`, `identifier`, `description` to the rest of the system?**
  _382 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07885763000852515 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.11764705882352941 - nodes in this community are weakly interconnected._
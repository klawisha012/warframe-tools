# Graph Report - warframe-tools  (2026-12-09)

## Corpus Check
- 184 files · ~429,180 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 5137 nodes · 13170 edges · 410 communities (189 shown, 221 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 379 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `8b14cb01`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- vertical_recovery.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- wayland.rs
- replay.rs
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
- launcher_worker.rs
- capability_reader.rs
- ocr_worker.rs
- ffi.rs
- engine.rs
- types.ts
- tas_combat.rs
- osstr
- sys_x11_linux.rs
- ReplayApp
- replay_3d.rs
- HazardDetector
- generate_parkour_links
- wf_mem/src/lib.rs
- App.tsx
- corridor_dp.rs
- ability_reader.rs
- Warframe Tools
- indoor_navmesh_router_tests.rs
- IndoorNavMesh
- vitals.rs
- devDependencies
- live.rs
- nav_v2_vertical_recovery_tests.rs
- TelemetrySanitizer
- overlay.rs
- ui_vision.rs
- compilerOptions
- wf_autopilot/src/abilities.rs
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- goal_router.rs
- SceneDump
- digest
- PredictiveInputArbiter
- TacticalSkillExecutor
- modal_worker.rs
- route_request
- firemode
- PrecisionArrivalController
- cipher_fallback_timeout_s
- FakeMem
- SpatialFailureMemory
- ballistics.rs
- ref:stylesheet:apps/wf-overlay/src/index.css
- ControlPanel.tsx
- eelog.rs
- super
- bounty_npcs
- SensedEntity
- permissions
- DynamicObstacle
- workers.rs
- replay_inspector.rs
- ability_controller_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- navmesh_overlay.rs
- nav_v2_executor_tests.rs
- TasPhysics
- nav_v2_pipeline_tests.rs
- MissionDirector
- plan_indoor_navmesh_with_dynamics
- Option
- .new
- audit_replay_dir
- Wfg2Builder
- uinput_linux.rs
- InputLeaseOwner
- inputleaseowner
- PhysicsModel
- triangulate.rs
- wf_recast_shim.cpp
- funnel_elastic_band_tests.rs
- director_tests.rs
- angular_diff_rad
- NavV2Pipeline
- tauri.conf.json
- dev_api.rs
- landscape/mod.rs
- EspCanvas.tsx
- wf_spatial/build.rs
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ReachabilityTable
- wf-bot/src/main.rs
- ocr_worker.py
- plan_parkour_chain
- capture.rs
- start
- TileCoord
- test_sig_scanner.py
- definitions
- Rust overlay
- ExportTests
- definitions
- load_preset_in
- Навигация и маршрут на миникарте
- entity_dump.py
- properties
- .new
- root_cause.rs
- Win32InputBackend
- triage-labels.md
- ArcSlot
- ioctl
- IndoorNavMeshDriver
- SCurveCameraArbiter
- Snapshot
- properties
- WfTilePolyMesh
- reachability_tests.rs
- Viewport3DState
- AsyncReplayWriter
- test_ability_probe.py
- WfQueryFilter
- minigames.rs
- Issue tracker: GitHub
- wf_recast_shim.h
- nav_v2_world_tests.rs
- sys_input_linux.rs
- adapters.rs
- DirectorObservation
- RawSeg
- ReplayStore
- AgentState
- Domain Docs
- start_as_start_eelog
- tas_abilities_tests.rs
- tas_arbiter_combat_tests.rs
- struct
- webviews
- webviews
- draw_3d_viewport
- WorldBarrierWorker
- Decision
- CapabilityRemote
- navmesh_triangulate_tests.rs
- Local3DPath
- Handoff: кросс-платформенная поддержка Linux + Wayland + KDE
- nav_v2_arrival_tests.rs
- director/mod.rs
- permissions
- wfs3_navmesh_bench.rs
- permissions
- ARCHITECTURE.md
- Capability
- wf_spatial/src/physics.rs
- Capability
- RcGuard
- RgbaFrame
- start_planner_thread
- desktop-schema.json
- CapabilityRemote
- windows-schema.json
- Geometry
- WfOffMeshLink
- input_lease.rs
- recast_ffi_tests.rs
- ADR-0031: Автономная подсистема способностей на чтении памяти (`Ability System`)
- Iso
- api.ts
- WfSolidBox
- LayerVisibility
- ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target)
- IncarnonController
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- agentstate
- aim
- align2
- WfCorridorPortal
- analyze_path_clearance
- angular_error_to_dir
- WfBakeConfig
- EspConfigDto
- 3. Как проверять
- ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека
- arc
- area_hazard
- area_low_ceil
- arrivaltargetkind
- asyncreplaywriter
- atomenum
- ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam
- ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment)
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
- AbilityBuildParams
- ReplaySession
- save_locomotion_to_toml
- 2. Что осталось сделать
- Self
- ProcessDiscoveryTests
- types.rs
- PxPerRadCalibrator
- identifier
- local
- local
- PresetFile
- ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease
- identifier
- .eval_p2_carry_to_socket

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 191 edges
2. `DynamicObstacle` - 64 edges
3. `Local3DPath` - 58 edges
4. `DecisionFrame` - 51 edges
5. `ReachabilityTable` - 44 edges
6. `plan_parkour_chain()` - 43 edges
7. `IndoorNavMesh` - 42 edges
8. `route_request()` - 41 edges
9. `PhysicsModel` - 41 edges
10. `TacticalSkillExecutor` - 40 edges

## Surprising Connections (you probably didn't know these)
- `indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks()` --calls--> `plan_indoor_corridor()`  [INFERRED]
  apps/wf-bot/src/runtime/navmesh_worker.rs → crates/wf_spatial/src/navmesh/corridor.rs
- `build_esp_frame()` --calls--> `project()`  [INFERRED]
  apps/wf-bot/src/tas/dev_api.rs → crates/wf_mem/src/lib.rs
- `build_standalone_combat_directive()` --calls--> `angular_error_to_dir()`  [INFERRED]
  apps/wf-bot/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `build_standalone_combat_directive()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/wf-bot/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `start_arbiter_thread()` --calls--> `angular_error_to_dir()`  [INFERRED]
  apps/wf-bot/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs

## Import Cycles
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`
- 2-file cycle: `crates/wf_mem/src/ability_reader.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/ability_reader.rs`
- 2-file cycle: `crates/wf_mem/src/hud_waypoint.rs -> crates/wf_mem/src/lib.rs -> crates/wf_mem/src/hud_waypoint.rs`

## Communities (410 total, 221 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "vertical_recovery.rs"
Cohesion: 0.08
Nodes (46): norm_xz_or(), SkillContext, ActiveClimb, ActiveDrop, ActiveStaticRecovery, compute_wall_separation_dir_xz(), constrain_to_forward_halfplane(), detect_drop_railing() (+38 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.12
Nodes (16): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+8 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.07
Nodes (56): execute_raycast(), execute_reload(), run_elapsed(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest (+48 more)

### Community 4 - "wayland.rs"
Cohesion: 0.20
Nodes (17): ApplicationWindow, gtk_window(), GtkLayerShellEdge, GtkLayerShellKeyboardMode, GtkLayerShellLayer, init_layer_surface(), layer_shell_supported(), listen_portal_shortcuts() (+9 more)

### Community 5 - "replay.rs"
Cohesion: 0.08
Nodes (66): dyn_obs_near(), BufWriter, aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir() (+58 more)

### Community 6 - "ability_probe.py"
Cohesion: 0.08
Nodes (46): Process, _analyze_slot_diff(), BufferMem, capture_live_suit_mem(), decode_enc_f32(), _deref_handle(), diff_ability_snapshots(), is_necramech_hierarchy() (+38 more)

### Community 7 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 9 - "reader.rs"
Cohesion: 0.07
Nodes (86): Name, all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture (+78 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.13
Nodes (38): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+30 more)

### Community 11 - "KeySequencer"
Cohesion: 0.20
Nodes (3): KeySequencer, Option, Vec

### Community 13 - "hud_waypoint.rs"
Cohesion: 0.16
Nodes (32): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+24 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.08
Nodes (35): collections, string, analyse(), common_type(), _contradicts(), _f(), field_name(), infer() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 16 - "launcher_worker.rs"
Cohesion: 0.13
Nodes (18): box_at(), classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick (+10 more)

### Community 17 - "capability_reader.rs"
Cohesion: 0.06
Nodes (63): avatar_form_from_vehicle(), cap_cell(), classifies_all_six_warframes_and_generic_fallback(), classifies_interactive_markers_and_publishes_global_snapshot(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci() (+55 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.06
Nodes (49): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), parse_toggle_abilities_hotkey(), Default, LocomotionPolicy (+41 more)

### Community 19 - "ffi.rs"
Cohesion: 0.09
Nodes (28): c_void, bake_tile(), bake_tile_polymesh(), bake_tile_polymesh_with_solids(), DetourNavMesh, flatten_soup(), link_cost_trampoline(), RawTileData (+20 more)

### Community 20 - "engine.rs"
Cohesion: 0.06
Nodes (44): build_no_locomotion_directive(), build_standalone_combat_directive(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), default_tas_config_disables_operator_and_uses_universal_parkour(), downed_capture_target_during_interact_objective_suppresses_combat(), evaluate_live_mission(), incarnon_controller_triggers_instantly_and_pauses_all_actions_until_transform_finishes() (+36 more)

### Community 21 - "types.ts"
Cohesion: 0.06
Nodes (43): HOLD_MAX_MS, HOLD_MIN_MS, PERIODIC_MIN_INTERVAL_S, AbilitiesTab(), AbilitiesTabProps, AVATAR_FORM_LABELS, BadgeTone, defaultModeForKind() (+35 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.17
Nodes (23): MoveMode, CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point() (+15 more)

### Community 24 - "sys_x11_linux.rs"
Cohesion: 0.18
Nodes (30): Atom, connection, active_window_id(), active_window_pid(), alive(), Candidate, client_rect(), dead() (+22 more)

### Community 25 - "ReplayApp"
Cohesion: 0.16
Nodes (17): App, apply_theme(), inspected_key(), ReplayApp, Context, Instant, Option, PathBuf (+9 more)

### Community 26 - "replay_3d.rs"
Cohesion: 0.17
Nodes (39): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets(), append_inspected_highlight() (+31 more)

### Community 27 - "HazardDetector"
Cohesion: 0.17
Nodes (11): DoorApproachTrack, HazardDetector, HazardTickInput, polyline_intersects_hazard(), B, Option, Vec, seg_dist_xz() (+3 more)

### Community 28 - "generate_parkour_links"
Cohesion: 0.15
Nodes (29): pricer_without_wall_hop(), aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial() (+21 more)

### Community 29 - "wf_mem/src/lib.rs"
Cohesion: 0.10
Nodes (27): aim_shim_as_aim, active_window(), classify_hitproxy_weakpoint_multiplier(), estimate_head_height(), find_game_window(), is_low_profile_enemy(), is_non_hostile_npc(), is_selected() (+19 more)

### Community 30 - "App.tsx"
Cohesion: 0.20
Nodes (27): buildDaemonBaseUrl(), deleteAbilityProfile(), fetchEspConfig(), fetchObjects(), fetchPresets(), fetchRouteAudit(), fetchState(), fetchTune() (+19 more)

### Community 31 - "corridor_dp.rs"
Cohesion: 0.16
Nodes (30): air_dist(), air_roll_ceiling_clear(), air_speed(), air_time_for_dist(), angle_between_xz(), bj_ceiling_clear(), chord_aligned(), CorridorDpPlan (+22 more)

### Community 32 - "ability_reader.rs"
Cohesion: 0.11
Nodes (43): AbilityBarSnapshot, AbilityOffsets, build_hud_fixture(), decodes_heap_sso_timer_and_mm_ss_format(), decodes_lua_sso_cpp_timers_cooldowns_and_channeled_slots(), decodes_necramech_archwing_and_two_slot_operator_forms(), default_offsets_are_verified_and_zero_offsets_fail_closed(), deref_handle() (+35 more)

### Community 33 - "Warframe Tools"
Cohesion: 0.22
Nodes (8): 1. Модель мира и геометрия, 2. Навигация и поиск пути (`Nav v2`, слои 1–2), 3. Архитектура воркеров, безопасности и оркестрации, 4. Тактическое движение, физика и ввод (`Nav v2`, слои 3–4), 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, 7. Платформа, Warframe Tools

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.11
Nodes (38): plan_indoor_corridor(), mark_respawn_pits(), plan_indoor_navmesh(), plan_indoor_navmesh_with_pricer(), B, Option, clearance_biased_funnel_centers_doorway_pulls_wide_corner_and_populates_segment_metadata(), corner_start_separation_rejects_wall_clipping_sep() (+30 more)

### Community 35 - "IndoorNavMesh"
Cohesion: 0.07
Nodes (24): cell, filter_parkour_borders(), IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, ParkourLinkPricer (+16 more)

### Community 37 - "vitals.rs"
Cohesion: 0.14
Nodes (33): active_behavior_uses_charges(), build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem (+25 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (82): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+74 more)

### Community 40 - "nav_v2_vertical_recovery_tests.rs"
Cohesion: 0.15
Nodes (20): guided_climb_balcony_5_5m_chains_bj_apex_dj_and_air_roll_onto_landing_pad(), guided_climb_closed_loop_prediction_brakes_on_overshoot_and_fires_dj_or_air_roll_when_short(), guided_climb_gap_leap_crosses_chasm_without_premature_completion(), guided_climb_penalizes_link_after_two_misses_and_reroutes_onto_real_navmesh_stairs(), guided_climb_refuses_to_latch_when_far_off_launch_floor(), guided_climb_vaults_popup_barrier_with_low_bj_and_uses_dj_under_low_ceiling(), guided_climb_wall_hop_shaft_14m_climbs_real_navmesh_shaft_and_mantles_top(), guided_drop_avoids_respawn_pit_hops_railing_and_cancels_heavy_landing() (+12 more)

### Community 41 - "TelemetrySanitizer"
Cohesion: 0.25
Nodes (3): direct_fallback_path(), Self, TelemetrySanitizer

### Community 42 - "overlay.rs"
Cohesion: 0.14
Nodes (25): apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), register_toggle_shortcut(), AppHandle, AtomicBool (+17 more)

### Community 43 - "ui_vision.rs"
Cohesion: 0.13
Nodes (32): analyze_modal_frame(), classify_incarnon_reticle(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), detect_incarnon_full_charge(), detect_incarnon_full_charge_distinguishes_full_active_partial_red_glow_and_flash(), edit_distance() (+24 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "wf_autopilot/src/abilities.rs"
Cohesion: 0.11
Nodes (5): DesyncCorrection, DesyncObserver, Option, step_kdrive_turn(), wrap_pi()

### Community 46 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 47 - "goal_router.rs"
Cohesion: 0.10
Nodes (24): CorridorRebuildEvent, exp_binary_search_furthest(), exp_binary_search_furthest_matches_linear_in_o_log_jump_probes(), finite3(), GoalRouteInput, GoalRouter, GoalRouteUpdate, has_unconsidered_hazard_on_remaining() (+16 more)

### Community 48 - "SceneDump"
Cohesion: 0.14
Nodes (20): TraceSample, binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), Fn, Option, Path, Result, Self, String (+12 more)

### Community 50 - "PredictiveInputArbiter"
Cohesion: 0.11
Nodes (19): FlatInputOwner, nonzero_dir3(), PredictiveArbiterInput, PredictiveArbiterInput<'static>, PredictiveArbiterOutput, PredictiveInputArbiter, Default, Option (+11 more)

### Community 51 - "TacticalSkillExecutor"
Cohesion: 0.11
Nodes (19): AheadWindow, compensate_dj_momentum(), compute_look_and_preturn(), curb_hop_cell(), CurbHopLock, detect_curb_step(), dir3_from_xz_pitch(), dot2() (+11 more)

### Community 52 - "modal_worker.rs"
Cohesion: 0.10
Nodes (27): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+19 more)

### Community 53 - "route_request"
Cohesion: 0.15
Nodes (32): global_input_lease(), Mutex, apply_ctrl(), build_esp_frame(), build_objects(), build_route(), build_state(), build_world() (+24 more)

### Community 55 - "PrecisionArrivalController"
Cohesion: 0.15
Nodes (15): ArrivalDecision, ArrivalInput, ArrivalTargetKind, detect_approach_curb(), effective_interact_radius(), finite3(), horizontal_wall_blocked(), norm3_or() (+7 more)

### Community 57 - "FakeMem"
Cohesion: 0.22
Nodes (3): math, FakeMem, HudWaypointProbeTests

### Community 58 - "SpatialFailureMemory"
Cohesion: 0.13
Nodes (6): FailureCluster, FailureEscalation, FailureReason, Self, SpatialFailureMemory, DynamicCostBox

### Community 59 - "ballistics.rs"
Cohesion: 0.14
Nodes (21): bisect_zero(), ImpactPrediction, ImpulseKind, ImpulseObservation, LintelConstraint, ParabolicTubeOutcome, predict_impact_point(), rls_1d_update() (+13 more)

### Community 61 - "ControlPanel.tsx"
Cohesion: 0.07
Nodes (61): ControlPanel(), ControlPanelProps, FLAT_TABS, NAV_GROUPS, NavGroupDef, NavTabDef, formatLocomotionLabel(), HudBadge() (+53 more)

### Community 62 - "eelog.rs"
Cohesion: 0.07
Nodes (43): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), dispatch_cinematic_skip_key(), eelog_path(), EeLogEvent, EeLogParser, EeLogSession, EeLogState (+35 more)

### Community 63 - "super"
Cohesion: 0.06
Nodes (70): config_lock(), config_path(), current_config(), default_state(), delete_profile(), global_store_accessors_persist_and_publish_state(), init_from_disk(), latest_state() (+62 more)

### Community 65 - "SensedEntity"
Cohesion: 0.16
Nodes (22): is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_objective(), is_elevator_panel() (+14 more)

### Community 66 - "permissions"
Cohesion: 0.12
Nodes (15): description, identifier, permissions, $schema, windows, core:default, core:window:allow-hide, core:window:allow-set-ignore-cursor-events (+7 more)

### Community 67 - "DynamicObstacle"
Cohesion: 0.14
Nodes (43): plan_navmesh_with_boxes(), dxz(), BandNode, build_segment_metadata(), build_segment_metadata_cached(), collect_blocking_dynamics(), crouch_corridor_sweep(), detour_blocking_dynamics() (+35 more)

### Community 68 - "workers.rs"
Cohesion: 0.05
Nodes (23): GuardContext, GuardOrchestrator, GuardWorker, Box, Default, Self, Send, Sync (+15 more)

### Community 69 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 70 - "ability_controller_tests.rs"
Cohesion: 0.09
Nodes (49): CastGesture, AbilityCastCommand, AbilityController, AbilityTickInput, AbilityTickOutput, has_enough_energy(), ModeKind, on_cooldown() (+41 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.10
Nodes (23): argparse, ctypes, ctypes_wintypes, sys, classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos() (+15 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 73 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (25): above_cut(), append_ab_route_geometry(), append_parabolic_link(), append_wall_hop_shaft_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings (+17 more)

### Community 74 - "nav_v2_executor_tests.rs"
Cohesion: 0.08
Nodes (43): corridorsegment, all_seven_warframe_abilities_trigger_when_enabled_and_block_when_disabled(), build_test_landscape(), eval_flight(), flight_follow_corridor_applies_wall_and_ceiling_repulsion_below_1_1m_clearance(), flight_follow_corridor_binary_search_finds_exact_furthest_clear_chord_before_wall(), flight_follow_corridor_takes_3d_los_chord_shortcuts_and_boosts_on_long_clear_chords(), flight_follow_corridor_titania_razorwing_radius_threads_narrow_gap_blocking_standard_flight() (+35 more)

### Community 75 - "TasPhysics"
Cohesion: 0.23
Nodes (11): clear_los_range_m(), step_archwing_6dof(), norm2(), norm3(), Default, Option, Vec, seg_aabb_hit() (+3 more)

### Community 76 - "nav_v2_pipeline_tests.rs"
Cohesion: 0.21
Nodes (18): abilitybuildparams, matrix_from_yaw_pitch(), build_corner_into_straight_corridor(), combat_owns_camera_never_poisons_impulse_calibrator_with_ghost_samples(), end_to_end_combat_standoff_and_sanitized_telemetry_metrics(), end_to_end_corridor_bake_corner_slide_roll_parkour_chain_precision_arrival_and_arbiter(), end_to_end_guided_climb_reaches_elevated_balcony_via_parkour_offmesh_link(), end_to_end_landscape_bridge_routes_open_world_and_triggers_archwing() (+10 more)

### Community 77 - "MissionDirector"
Cohesion: 0.17
Nodes (14): chase_atom(), DirectorConfig, hold_atom(), interact_atom(), MissionDirector, nearest(), RawAtom, Default (+6 more)

### Community 78 - "plan_indoor_navmesh_with_dynamics"
Cohesion: 0.46
Nodes (7): d3(), build_dynamic_cost_boxes(), center_walking_corners(), plan_indoor_navmesh_with_dynamics(), ParkourLinkPricer, Vec, shortcut_flight_3d()

### Community 79 - "Option"
Cohesion: 0.11
Nodes (27): build_nav_v2_replay_records(), build_scene_dump(), collect_dynamic_targets(), current_or_last_replay_id(), derive_ability_guard_gate(), derive_ability_guard_gate_blocks_safety_guards_modals_lease_incarnon_and_kdrive(), ExportWorldJob, LiveMissionEval (+19 more)

### Community 80 - ".new"
Cohesion: 0.13
Nodes (20): append_dynamic_targets_emits_geometry_for_npcs_and_combat_target(), arc_probes_distinguish_ceiling_roll_and_bj_off_route(), camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), ceiling_cut_filters_geometry_above_player_plus_height(), clipping_overlay_highlights_clip_and_tight_segments_on_route_and_trail(), compute_camera_vp_handles_all_three_modes(), GlRenderer, mul_mat4_vec4() (+12 more)

### Community 82 - "Wfg2Builder"
Cohesion: 0.28
Nodes (10): assert_vec3_near(), build_floor_into(), clearance_gradient_xz_points_strictly_away_from_nearest_wall_in_narrow_corridor(), closest_point_and_normal_exact_for_box_sphere_and_capsule(), closest_point_and_normal_exact_for_convex_mesh_and_height(), multistory_3d_bvh_isolates_stacked_floors_and_matches_single_floor_reference(), Option, Self (+2 more)

### Community 83 - "uinput_linux.rs"
Cohesion: 0.11
Nodes (25): key_to_scancode(), Option, char_events(), char_key(), cursor_events(), every_printable_ascii_char_types_on_the_us_layout(), ioc(), key_events() (+17 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.20
Nodes (4): InputLeaseManager<B>, Duration, Instant, InputLeaseOwner

### Community 87 - "PhysicsModel"
Cohesion: 0.13
Nodes (11): ImpulseCalibrator, Self, corner_speed_cap(), ground_step_time(), ParabolicArcChecker, BallisticTubeArcChecker, AlwaysClearChecker, LCornerWallChecker (+3 more)

### Community 88 - "triangulate.rs"
Cohesion: 0.27
Nodes (33): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_shape(), append_sphere(), box_obb_from_shape() (+25 more)

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.12
Nodes (26): cmath, wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at() (+18 more)

### Community 90 - "funnel_elastic_band_tests.rs"
Cohesion: 0.23
Nodes (12): audit_corridor_clips(), point_in_aabb(), Vec, seg_hits_aabb(), longest_uninterrupted_straight_run(), make_portal(), max_turn_angle(), narrow_doorway_low_vent_and_offmesh_link_anchors_stay_centered_and_exact() (+4 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.16
Nodes (6): capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract(), interactivebarrierkind

### Community 93 - "NavV2Pipeline"
Cohesion: 0.07
Nodes (22): camera_basis_from_matrix, is_impulse_aligned(), NoopSkillExtension, SkillDirective, SkillExtension, CompositeNavV2Extension, CompositeNavV2Extension<'a, 'b>, dp_step_reason() (+14 more)

### Community 94 - "tauri.conf.json"
Cohesion: 0.12
Nodes (16): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+8 more)

### Community 95 - "dev_api.rs"
Cohesion: 0.06
Nodes (44): AbilitiesPatchRequest, append_ocr_log(), audit_route_3d(), build_trace_events(), build_trace_report(), build_trace_summary(), configured_port(), EspConfigPatch (+36 more)

### Community 96 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (34): binaryheap, AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack (+26 more)

### Community 97 - "EspCanvas.tsx"
Cohesion: 0.20
Nodes (15): DEFAULT_DAEMON_PORT, fetchEspFrame(), drawEspFrame(), EspCanvas(), itemColor(), RARITY_COLORS, root, getDaemonPort() (+7 more)

### Community 99 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 100 - "ReachabilityTable"
Cohesion: 0.14
Nodes (16): IndoorCorridorQuery, Option, fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell() (+8 more)

### Community 101 - "wf-bot/src/main.rs"
Cohesion: 0.16
Nodes (15): cli_arg_value(), cli_has_flag(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, key_down(), main(), Drop (+7 more)

### Community 102 - "ocr_worker.py"
Cohesion: 0.11
Nodes (30): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+22 more)

### Community 103 - "plan_parkour_chain"
Cohesion: 0.30
Nodes (15): plan_parkour_chain(), calibrated_35ms_model_90deg_tight_corner_at_12m_schedules_pre_corner_ground_roll(), calibrated_35ms_model_90deg_wide_corner_at_12m_redirects_with_double_jump_not_wall_slam(), degenerate_and_empty_paths_return_none(), full_45m_solve_is_deterministic_and_under_budget(), low_doorway_lintel_at_4m_selects_ground_roll_then_bullet_jump_air_roll(), low_doorway_segment_metadata_selects_ground_roll_then_bullet_jump_air_roll(), low_vent_ceiling_below_1_85m_emits_zero_bullet_jumps_and_uses_slide() (+7 more)

### Community 105 - "capture.rs"
Cohesion: 0.07
Nodes (45): bgra_to_rgba(), bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_area(), capture_area_wire_format_matches_kwin_signature(), capture_body(), capture_client_roi() (+37 more)

### Community 107 - "TileCoord"
Cohesion: 0.29
Nodes (13): BatchSnapshot, Focus, MockDriver, MockSnapshot, pick_next_tile(), player_dist_xz(), Send, Vec (+5 more)

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.11
Nodes (18): datetime, hashlib, json, pathlib, re, tempfile, classes_from_snapshot(), code() (+10 more)

### Community 109 - "definitions"
Cohesion: 0.13
Nodes (15): definitions, Identifier, Number, PermissionEntry, Target, Value, oneOf, anyOf (+7 more)

### Community 112 - "definitions"
Cohesion: 0.13
Nodes (15): definitions, Identifier, Number, PermissionEntry, Target, Value, oneOf, anyOf (+7 more)

### Community 113 - "load_preset_in"
Cohesion: 0.31
Nodes (16): active_preset(), apply_esp_config_patch(), delete_preset_in(), esp_config(), http_state_tune_and_reset_update_locomotion_policy_and_persist_toml(), list_presets_in(), load_preset_in(), preset_file_path() (+8 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.24
Nodes (19): Exception, _active_rvas(), capture(), export_catalog(), find_warframe_pid(), header(), main(), ProcessEntry32W (+11 more)

### Community 116 - "properties"
Cohesion: 0.15
Nodes (13): properties, default, description, type, array, null, description, type (+5 more)

### Community 117 - ".new"
Cohesion: 0.27
Nodes (12): drop_shuts_down_cleanly_while_idle_and_while_baking(), empty_geom(), indoor_navmesh_worker_parallel_bake_and_concurrent_queries_have_zero_deadlocks(), NavMeshWorker<D>, parallel_batch_driver_publishes_immediate_player_priority_first_then_full_mission_and_links(), prioritizes_tiles_within_64m_of_player_and_goal_then_drains_rest_into_arc_slot(), Drop, Duration (+4 more)

### Community 118 - "root_cause.rs"
Cohesion: 0.20
Nodes (11): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+3 more)

### Community 121 - "ArcSlot"
Cohesion: 0.23
Nodes (10): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+2 more)

### Community 122 - "ioctl"
Cohesion: 0.29
Nodes (10): ioctl(), ioctl_value(), live_uinput_device_appears(), Result, Self, String, T, c_int (+2 more)

### Community 123 - "IndoorNavMeshDriver"
Cohesion: 0.20
Nodes (6): IndoorNavMeshDriver, Arc, Default, Option, Self, Vec

### Community 124 - "SCurveCameraArbiter"
Cohesion: 0.13
Nodes (7): CursorModeStepOutput, Default, Option, Self, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 125 - "Snapshot"
Cohesion: 0.22
Nodes (14): BatchMockDriver, NavMeshWorker, Arc, AtomicBool, Condvar, D, JoinHandle, Mutex (+6 more)

### Community 126 - "properties"
Cohesion: 0.15
Nodes (13): properties, default, description, type, array, null, description, type (+5 more)

### Community 127 - "WfTilePolyMesh"
Cohesion: 0.12
Nodes (23): bake_tile_polymesh_internal(), build_tile_data_internal(), wf_bake_tile(), wf_bake_tile_polymesh(), wf_free_tile_polymesh(), wf_polymesh_build_tile_data(), WfSolidConvex, aabb_hi (+15 more)

### Community 128 - "reachability_tests.rs"
Cohesion: 0.24
Nodes (5): best_pitch_for_high_balconies_reaches_steep_pitch_and_rejects_unreachable(), calibrated_parkour_model(), parkour_envelope_covers_bj_air_roll_and_double_jump_accurately(), instant, size_of

### Community 129 - "Viewport3DState"
Cohesion: 0.19
Nodes (15): CameraMode, CollisionDisplay, draw_3d_hud_overlay(), draw_dynamic_target_labels(), invert_mat4(), project_to_screen(), Arc, Default (+7 more)

### Community 130 - "AsyncReplayWriter"
Cohesion: 0.06
Nodes (37): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+29 more)

### Community 131 - "test_ability_probe.py"
Cohesion: 0.13
Nodes (8): AbilityDiffProbeTests, _encode_enc_f32(), EntityDumpNecramechCatalogTests, _make_suit_pair_fixture(), OutputAndCliTests, _put_enc_f32(), Build synthetic before/after PowerSuit buffers with a 4-slot ability bar and…, SuitEnergyDiagnosticsTests

### Community 132 - "WfQueryFilter"
Cohesion: 0.14
Nodes (18): extract_portal_points(), find_nearest_poly_with_fallback(), seg_hits_aabb_3d(), wf_navmesh_find_portal_corridor(), WfQueryFilter, m_cb, m_dyn_box_count, m_dyn_boxes (+10 more)

### Community 133 - "minigames.rs"
Cohesion: 0.06
Nodes (53): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+45 more)

### Community 134 - "Issue tracker: GitHub"
Cohesion: 0.33
Nodes (5): Conventions, Delete after completion, Fetch, Issue tracker: GitHub, Publishing via `gh`

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.10
Nodes (19): WfBorderEdge, a, b, outward_xz, poly_ref, WfDynamicCostBox, cost_mult, hi (+11 more)

### Community 136 - "nav_v2_world_tests.rs"
Cohesion: 0.17
Nodes (7): build_dual_doorway_room(), goal_router_rebuilds_strictly_on_three_events_and_detours_stamped_updraft(), goal_router_uses_hud_waypoint_as_doorway_branch_bias_and_ignores_180m_ping_pong(), locked_door_triggers_hazard_intersected_detour_and_180m_initial_hud_glitch_is_rejected(), respawn_pit_detector_stamps_persistent_aabb_on_fall_teleport_only(), tick_input(), updraft_detector_stamps_without_upper_vy_cap_after_two_ticks_and_detours_navmesh()

### Community 137 - "sys_input_linux.rs"
Cohesion: 0.05
Nodes (55): asrawfd, device_bitmap(), Devices, evdev_to_vk(), event_paths(), eviocgkey(), global_bitmap(), live_device_bitmap_reads_evdev_nodes() (+47 more)

### Community 138 - "adapters.rs"
Cohesion: 0.08
Nodes (32): AbilityTrigger, any_frame_ability_allowed(), binary_search_furthest_clear(), binary_search_furthest_clear_matches_linear_in_log_n_probes(), ChordProbe, flight_capsule_clear(), FlightFollowCorridor, FlightFollowDecision (+24 more)

### Community 139 - "DirectorObservation"
Cohesion: 0.48
Nodes (5): is_blocking_pressure_plate(), is_destructible_grate(), is_force_hazard(), DirectorObservation, Vec

### Community 140 - "RawSeg"
Cohesion: 0.18
Nodes (6): CorridorDpConfig, RawSeg, resolve_stop_goal_s(), Self, sample_raw_corridor(), CorridorEdgeKind

### Community 141 - "ReplayStore"
Cohesion: 0.11
Nodes (35): args(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics(), replay_report_loads_wfs3_by_default_and_respects_geometry_flags() (+27 more)

### Community 142 - "AgentState"
Cohesion: 0.14
Nodes (7): profile_label(), predicts_air_wall_hit(), AgentState, MovementProfile, Default, Self, SpeedCalibrator

### Community 143 - "Domain Docs"
Cohesion: 0.40
Nodes (4): Before exploring, read these, Domain Docs, Layout, Vocabulary and ADR alignment

### Community 145 - "tas_abilities_tests.rs"
Cohesion: 0.46
Nodes (7): box_tris(), corridor_geom(), floor_quad(), Vec, titania_razorwing_capsule_and_desync_observer(), volt_speed_gauss_rush_and_open_world_vehicle_kinematics(), wukong_cloud_walker_ghost_flight_and_combat_filtering()

### Community 146 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.15
Nodes (10): box_tris(), combat_does_not_shoot_through_balcony_fence_in_coll_geom(), combat_priority_and_non_weapon_mode_suppression(), Vec, weakpoint_only_aims_at_max_multiplier_and_never_falls_back_to_body(), box_tris(), floor_quad(), physics_never_tunnels_through_thin_wall() (+2 more)

### Community 147 - "struct"
Cohesion: 0.17
Nodes (3): struct, FakeProcess, InferTests

### Community 148 - "webviews"
Cohesion: 0.20
Nodes (10): type, webviews, windows, items, description, items, type, description (+2 more)

### Community 149 - "webviews"
Cohesion: 0.20
Nodes (10): type, webviews, windows, items, description, items, type, description (+2 more)

### Community 150 - "draw_3d_viewport"
Cohesion: 0.26
Nodes (16): add3(), compute_camera_vp(), cross3(), desired_follow_geometry(), draw_3d_viewport(), handle_camera_input(), look_at_mat4(), move_free_camera() (+8 more)

### Community 151 - "WorldBarrierWorker"
Cohesion: 0.17
Nodes (8): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker, RespawnPit

### Community 152 - "Decision"
Cohesion: 0.20
Nodes (10): Decision, Критерии проверки каждой фазы, План внедрения, Правила для кода (действуют с Фазы 1), Правило доступа к игре (незаметность), Реестр платформенных заглушек после Фазы 4, Что сделано в Фазе 3, Что сделано в Фазе 4 (+2 more)

### Community 153 - "CapabilityRemote"
Cohesion: 0.22
Nodes (9): description, properties, required, type, CapabilityRemote, urls, urls, description (+1 more)

### Community 154 - "navmesh_triangulate_tests.rs"
Cohesion: 0.35
Nodes (14): triangulate_region(), assert_soup_valid(), capsule_sphere_and_height_triangulate_with_outward_normals_and_holes(), cross(), dot(), level_bounds_empty_returns_none_and_nonempty_returns_union(), mesh_filters_nan_and_degenerate_tris_and_applies_world_transform(), quat_y() (+6 more)

### Community 155 - "Local3DPath"
Cohesion: 0.27
Nodes (18): angle_between_xz(), compute_post_corner_dir(), compute_straight_chord_dir(), CorridorEvent, first_nonzero_dir_xz(), geom_turn_angle(), initial_corridor_dir_xz(), norm_xz() (+10 more)

### Community 156 - "Handoff: кросс-платформенная поддержка Linux + Wayland + KDE"
Cohesion: 0.17
Nodes (10): ADR-0030: Кросс-платформенная поддержка Linux + Wayland + KDE (игра под Proton), Consequences, Considered Options, Context, 1. Состояние одной страницей, 4. Правила, которые нельзя нарушать, 5. Ошибки, которые поймал только живой запуск, 6. Факты об окружении (чтобы не выводить заново) (+2 more)

### Community 157 - "nav_v2_arrival_tests.rs"
Cohesion: 0.33
Nodes (14): airborne_arrival_at_22_m_s_uses_aim_glide_and_counter_wasd_brake_then_settles(), combat_standoff_keeps_5_to_8_m_ring_from_point_blank_and_far_starts_wasd_only(), combat_standoff_wall_probe_flips_strafe_and_holds_when_boxed_in(), eval_single(), extraction_pad_sweeps_after_3s_motionless_hold(), extraction_pad_walks_inward_from_1_9m_and_runs_monotonic_expanding_spiral_without_reset(), frame_to_phys_keys(), grounded_approach_18_and_25_m_s_brakes_smoothly_with_zero_overshoot_and_zero_reversals() (+6 more)

### Community 158 - "director/mod.rs"
Cohesion: 0.32
Nodes (6): bounty_tier_slot_norm(), DirectorDecision, ModalAction, PartialEq, TypedMissionFlags, open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue()

### Community 159 - "permissions"
Cohesion: 0.29
Nodes (7): $ref, description, items, type, uniqueItems, items, permissions

### Community 160 - "wfs3_navmesh_bench.rs"
Cohesion: 0.21
Nodes (20): bench_indoor_navmesh_candidate(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_mission_milestones(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+12 more)

### Community 161 - "permissions"
Cohesion: 0.29
Nodes (7): $ref, description, items, type, uniqueItems, items, permissions

### Community 162 - "ARCHITECTURE.md"
Cohesion: 0.38
Nodes (3): ADR-0024: Indoor NavMesh (Recast/Detour) и Parkour Off-Mesh Link в закрытых миссиях, Consequences, Considered Options

### Community 163 - "Capability"
Cohesion: 0.33
Nodes (6): description, required, type, Capability, identifier, permissions

### Community 164 - "wf_spatial/src/physics.rs"
Cohesion: 0.32
Nodes (8): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), Option, Self

### Community 165 - "Capability"
Cohesion: 0.33
Nodes (6): description, required, type, Capability, identifier, permissions

### Community 166 - "RcGuard"
Cohesion: 0.14
Nodes (13): compute_clearance_opening_mask(), RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield (+5 more)

### Community 167 - "RgbaFrame"
Cohesion: 0.21
Nodes (10): find_warframe_window(), rgba_frame_to_rgb_image_preserves_channels(), RgbaFrame, Option, screen_rect(), paint_disc_vh(), paint_segment_vh(), render_synthetic_corpus_frame() (+2 more)

### Community 168 - "start_planner_thread"
Cohesion: 0.14
Nodes (22): AbilityDispatch, AbilityStepParams, directive_slot(), EngineHandles, incarnon_memory_needs_pause(), map_weapon_state(), no_locomotion_directive_stays_active_for_abilities_without_touching_wasd(), NoLocomotionTickInput (+14 more)

### Community 169 - "desktop-schema.json"
Cohesion: 0.40
Nodes (4): anyOf, description, $schema, title

### Community 170 - "CapabilityRemote"
Cohesion: 0.22
Nodes (9): description, properties, required, type, CapabilityRemote, urls, urls, description (+1 more)

### Community 171 - "windows-schema.json"
Cohesion: 0.40
Nodes (4): anyOf, description, $schema, title

### Community 172 - "Geometry"
Cohesion: 0.07
Nodes (65): xform_shape_point(), actor_array(), actors(), add(), capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), ClosestSurface, conj(), convex_closest() (+57 more)

### Community 173 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 174 - "input_lease.rs"
Cohesion: 0.11
Nodes (19): focus_guard_immediately_aborts_highest_other_owner(), InputBackend, InputLeaseManager, InputLeaseManager<PlatformInputBackend>, KeyIn, MockBackend, MockEvent, MouseIn (+11 more)

### Community 175 - "recast_ffi_tests.rs"
Cohesion: 0.26
Nodes (8): mark_box_area_pit_excludes_polygons_without_tile_rebuild(), navmesh_is_send_sync_and_supports_tile_remove(), offmesh_parkour_link_dynamic_cost_switches_route(), portal_corridor_exports_portals_offmesh_links_and_dynamic_cost_detour_without_mutation(), push_box(), push_ramp_z(), synthetic_scene_floor_ramp_two_floors_narrow_doorway_and_low_vent(), physicsmodel

### Community 176 - "ADR-0031: Автономная подсистема способностей на чтении памяти (`Ability System`)"
Cohesion: 0.33
Nodes (5): ADR-0031: Автономная подсистема способностей на чтении памяти (`Ability System`), Consequences, Considered Options, Context, Decision

### Community 177 - "Iso"
Cohesion: 0.50
Nodes (5): Iso, Option, V3, Vec, Wfg2Builder

### Community 178 - "api.ts"
Cohesion: 0.12
Nodes (33): finiteNumber(), normalizeAbilityProfile(), normalizeAbilityRuleMode(), normalizeAbilitySlotRule(), normalizeAbilitySlotState(), normalizeAbilitySlotTelemetry(), normalizeAbilitySystemConfig(), normalizeAbilitySystemState() (+25 more)

### Community 179 - "WfSolidBox"
Cohesion: 0.25
Nodes (8): WfSolidBox, aabb_hi, aabb_lo, axis_x, axis_y, axis_z, center, half

### Community 180 - "LayerVisibility"
Cohesion: 0.40
Nodes (3): LayerVisibility, Default, SharedLayers

### Community 181 - "ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target)"
Cohesion: 0.50
Nodes (4): ADR-0029: Nav v2 Speed & Stability Suite (45–60s Target), Контекст, Последствия, Решение

### Community 182 - "IncarnonController"
Cohesion: 0.38
Nodes (4): IncarnonController, IncarnonPhase, IncarnonStepOutput, Instant

### Community 183 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.33
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 188 - "WfCorridorPortal"
Cohesion: 0.29
Nodes (7): WfCorridorPortal, area, is_offmesh_link, left, link_user_id, poly_ref, right

### Community 191 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 193 - "EspConfigDto"
Cohesion: 0.22
Nodes (8): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), default_esp_max_dist_m(), EspConfigDto, LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 195 - "3. Как проверять"
Cohesion: 0.33
Nodes (6): 3.1. Тулчейн, 3.2. Перед каждым коммитом, 3.3. Живые тесты (`--ignored`), 3.4. Демон на Linux, 3.5. `wf-overlay`, 3. Как проверять

### Community 196 - "ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека"
Cohesion: 0.40
Nodes (5): ADR-0028: Чистая 4-слойная архитектура навигации (`Nav v2`) и удаление legacy-стека, Consequences, Considered Options, Context, Decision

### Community 203 - "ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam"
Cohesion: 0.50
Nodes (3): ADR-0023: Kinodynamic Reachability Table, временная маршрутизация паркур-срезов и Adaptive Tapered Beam, Consequences, Considered Options

### Community 204 - "ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment)"
Cohesion: 0.50
Nodes (3): ADR-0025: Уверенные решения паркура (Ballistic Carry Horizon, Pre-Align Gate и Maneuver Commitment), Consequences, Considered Options

### Community 205 - "ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision"
Cohesion: 0.50
Nodes (3): ADR-0026: Персистентный PaddleOCR PP-OCRv5 GPU-воркер и визуальная диагностика UI Vision, Consequences, Considered Options

### Community 206 - "ADR-0027: Corridor Maneuver Plan и Action Safety Tube"
Cohesion: 0.50
Nodes (3): ADR-0027: Corridor Maneuver Plan и Action Safety Tube, Consequences, Considered Options

### Community 395 - "AbilityBuildParams"
Cohesion: 0.27
Nodes (5): AbilityBuildParams, Default, Self, should_cancel_gauss_rush(), Self

### Community 397 - "save_locomotion_to_toml"
Cohesion: 0.60
Nodes (5): LocomotionPolicy, Path, Result, save_default_tas_toml(), save_locomotion_to_toml()

### Community 398 - "2. Что осталось сделать"
Cohesion: 0.40
Nodes (5): 2.1. Фаза 5 — калибровка и живые прогоны (нужно явное согласие владельца: автопилот сам играет на его аккаунте), 2.2. Фаза 6 — `wf-overlay` под Wayland, 2.3. Открытые вопросы, 2.4. Осознанно не сделано, 2. Что осталось сделать

### Community 401 - "types.rs"
Cohesion: 0.83
Nodes (3): NavMeshDebugSnapshot, NavMeshPoly, Vec

### Community 402 - "PxPerRadCalibrator"
Cohesion: 0.33
Nodes (3): PxPerRadCalibrator, Default, Self

### Community 403 - "identifier"
Cohesion: 0.67
Nodes (3): description, type, identifier

### Community 406 - "local"
Cohesion: 0.50
Nodes (4): default, description, type, local

### Community 407 - "local"
Cohesion: 0.50
Nodes (4): default, description, type, local

### Community 409 - "PresetFile"
Cohesion: 0.20
Nodes (12): AbilitiesDeleteResponse, AbilitiesMutationResponse, AbilitiesResponse, apply_tune_patch(), build_tune_map(), PresetFile, AbilitySystemConfig, AbilitySystemStateDto (+4 more)

### Community 410 - "ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease"
Cohesion: 0.50
Nodes (3): ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences, Considered Options

### Community 411 - "identifier"
Cohesion: 0.67
Nodes (3): description, type, identifier

### Community 413 - ".eval_p2_carry_to_socket"
Cohesion: 0.38
Nodes (4): is_pickup_for_item(), is_socket_for_item(), Option, CarryItemKind

## Knowledge Gaps
- **373 isolated node(s):** `$schema`, `identifier`, `description`, `main`, `esp` (+368 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **221 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `Viewport3DState`, `vertical_recovery.rs`, `nav_v2_world_tests.rs`, `adapters.rs`, `geometry_audit.rs`, `AgentState`, `tas_abilities_tests.rs`, `engine.rs`, `draw_3d_viewport`, `tas_combat.rs`, `replay_3d.rs`, `Local3DPath`, `generate_parkour_links`, `nav_v2_arrival_tests.rs`, `navmesh_triangulate_tests.rs`, `wfs3_navmesh_bench.rs`, `indoor_navmesh_router_tests.rs`, `IndoorNavMesh`, `start_planner_thread`, `TelemetrySanitizer`, `goal_router.rs`, `TacticalSkillExecutor`, `PrecisionArrivalController`, `ballistics.rs`, `DynamicObstacle`, `navmesh_overlay.rs`, `nav_v2_executor_tests.rs`, `TasPhysics`, `nav_v2_pipeline_tests.rs`, `plan_indoor_navmesh_with_dynamics`, `Wfg2Builder`, `PhysicsModel`, `triangulate.rs`, `funnel_elastic_band_tests.rs`, `NavV2Pipeline`, `dev_api.rs`, `landscape/mod.rs`, `ReachabilityTable`, `TileCoord`, `.new`, `IndoorNavMeshDriver`, `Snapshot`?**
  _High betweenness centrality (0.073) - this node is a cross-community bridge._
- **Why does `Local3DPath` connect `Local3DPath` to `wfs3_navmesh_bench.rs`, `indoor_navmesh_router_tests.rs`, `DynamicObstacle`, `ReachabilityTable`, `plan_parkour_chain`, `nav_v2_vertical_recovery_tests.rs`, `navmesh_overlay.rs`, `TelemetrySanitizer`, `adapters.rs`, `nav_v2_executor_tests.rs`, `plan_indoor_navmesh_with_dynamics`, `goal_router.rs`, `TacticalSkillExecutor`, `nav_v2_arrival_tests.rs`, `funnel_elastic_band_tests.rs`, `NavV2Pipeline`, `corridor_dp.rs`?**
  _High betweenness centrality (0.020) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `level_render.rs`, `vertical_recovery.rs`, `replay.rs`, `adapters.rs`, `geometry_audit.rs`, `AgentState`, `replay_3d.rs`, `HazardDetector`, `Local3DPath`, `nav_v2_arrival_tests.rs`, `Geometry`, `goal_router.rs`, `SceneDump`, `Iso`, `TacticalSkillExecutor`, `PrecisionArrivalController`, `ballistics.rs`, `TasPhysics`, `nav_v2_pipeline_tests.rs`, `plan_indoor_navmesh_with_dynamics`, `Option`, `PhysicsModel`, `NavV2Pipeline`, `dev_api.rs`, `ReachabilityTable`?**
  _High betweenness centrality (0.016) - this node is a cross-community bridge._
- **What connects `$schema`, `identifier`, `description` to the rest of the system?**
  _373 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `vertical_recovery.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07967806841046278 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.11764705882352941 - nodes in this community are weakly interconnected._
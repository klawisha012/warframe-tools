# Graph Report - warframe-tools  (2026-12-06)

## Corpus Check
- 172 files · ~324,764 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3817 nodes · 10093 edges · 157 communities (147 shown, 10 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 365 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `87d1b53c`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- air_field.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- physx.rs
- types.ts
- CapabilityModel
- Shared
- reader.rs
- geometry_audit.rs
- KeySequencer
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- contracts.rs
- ocr_worker.rs
- Rust overlay
- engine.rs
- OverlaySnapshot
- tas_combat.rs
- replay_3d.rs
- navmesh_worker.rs
- Geometry
- warframe-tas/src/main.rs
- DetourNavMesh
- AsyncReplayWriter
- escape.rs
- TabViews.tsx
- TasPlanner
- replay.rs
- dev_api.rs
- indoor_navmesh_router_tests.rs
- HeightMapGrid
- vitals.rs
- devDependencies
- live.rs
- GuardTier
- generate_for_medium
- .new
- modal_worker.rs
- compilerOptions
- replay_inspector.rs
- audit_corridor_clips
- abilities.rs
- ReachabilityTable
- TasWorldRef
- landscape/mod.rs
- tas_arbiter.rs
- navmesh_overlay.rs
- generate_parkour_links
- UnifiedTasConfig
- movement_diagnosis.rs
- .name
- FakeMem
- LocomotionCtx
- IndoorNavMesh
- App.tsx
- PreAlignGuard
- tauri.conf.json
- ARCHITECTURE.md
- Warframe Tools
- SensedEntity
- permissions
- GuardWorker
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- WorkerId
- ReplayApp
- capability_reader.rs
- eelog.rs
- triage-labels.md
- draw_3d_viewport
- DirectorObservation
- Process
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- InputLeaseOwner
- Domain Docs
- GuardVerdict
- WorldBarrierWorker
- wf_recast_shim.cpp
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- TasAction
- root_cause.rs
- arbiter_scurve.rs
- locomotion_workers_tests.rs
- Iso
- replay_cmd.rs
- minigames.rs
- Self
- ocr_worker.py
- WorkerAction
- capture.rs
- InteractiveMarker
- AbilityHotkey
- test_sig_scanner.py
- ReplayStore
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ExportTests
- cs2_export.py
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- .new
- entity_dump.py
- tas_arbiter_combat_tests.rs
- PhysicsModel
- planners/safety.rs
- ProcessDiscoveryTests
- GuardContext
- plan_mpc
- PxPerRadCalibrator
- PlanContext
- LoadoutPolicyDto
- Option
- RcGuard
- ReplaySession
- save_ocr_image
- TasMpcPlan
- State
- WfQueryFilter
- AStarNode
- movement_core_tests.rs
- wf_recast_shim.h
- GaussWorker
- WfBakeConfig
- wfs3_navmesh_bench.rs
- WfOffMeshLink
- VoltWorker
- CapabilitySnapshot
- WfBorderEdge
- matrix_from_yaw_pitch
- wf_bake_tile
- OpenItem
- ParkourWorker
- TitaniaWorker
- WukongWorker
- FocusGuard
- NullifierGuard
- KDriveWorker
- LocomotionStateDto
- perspective_and_look_at_project_center_target_to_origin_ndc
- navigation_corridor_tests.rs
- execute_reload

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 143 edges
2. `TasWorldRef` - 55 edges
3. `TasAction` - 54 edges
4. `DecisionFrame` - 51 edges
5. `plan_mpc()` - 49 edges
6. `LocomotionCtx` - 47 edges
7. `AgentState` - 47 edges
8. `TasPlanner` - 46 edges
9. `DynamicObstacle` - 45 edges
10. `SensedEntity` - 37 edges

## Surprising Connections (you probably didn't know these)
- `profile_label()` --references--> `MovementProfile`  [EXTRACTED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/state.rs
- `sample_camera_kinematics_has_zero_spike_after_reset()` --calls--> `camera_basis_from_matrix()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `sample_camera_kinematics_has_zero_spike_after_reset()` --calls--> `matrix_from_yaw_pitch()`  [INFERRED]
  apps/warframe-tas/src/tas/engine.rs → crates/wf_autopilot/src/tas_arbiter.rs
- `extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9()` --calls--> `solve_grineer_step()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs
- `extract_corpus_hex_masks_and_solve_across_16x9_and_21x9()` --calls--> `rotate_hex_mask_cw()`  [INFERRED]
  apps/warframe-tas/src/ui_vision.rs → crates/wf_autopilot/src/minigames.rs

## Import Cycles
- 2-file cycle: `crates/wf_autopilot/src/lib.rs -> crates/wf_autopilot/src/movement_core.rs -> crates/wf_autopilot/src/lib.rs`
- 2-file cycle: `crates/wf_spatial/src/navmesh/corridor.rs -> crates/wf_spatial/src/navmesh/mod.rs -> crates/wf_spatial/src/navmesh/corridor.rs`

## Communities (157 total, 10 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "air_field.rs"
Cohesion: 0.10
Nodes (13): dot3(), dynamic_edge_penalty(), LandscapeGuidance, NavigationCorridor, normalize3(), Option, Self, Vec (+5 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.11
Nodes (42): execute_raycast(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse, DynamicObstacleDto (+34 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "physx.rs"
Cohesion: 0.06
Nodes (71): blocks_movement(), is_visual_static(), Item, blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key() (+63 more)

### Community 6 - "types.ts"
Cohesion: 0.09
Nodes (28): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts(), FrameAbilityToggles (+20 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.12
Nodes (14): should_cancel_gauss_rush(), CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default (+6 more)

### Community 8 - "Shared"
Cohesion: 0.19
Nodes (22): global_input_lease(), Mutex, build_objects(), build_world(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_screenshot() (+14 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (70): all_types(), AvatarTracker, build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static(), capture_with() (+62 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.15
Nodes (36): audit_detects_wall_clip_clear_route_dynamic_obstacle_and_hotspot_context(), audit_replay_dir(), audit_replay_geometry(), audit_skips_jump_segments_and_checks_walking_seg_zero(), audit_skips_popup_barrier_but_flags_tall_pillar(), box_tris(), ClearanceAcc, ClearanceCounts (+28 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.18
Nodes (11): back_flip_requires_ten_ticks_while_forward_jump_confirms_in_three(), HudWaypointConfig, HudWaypointStabilizer, is_reversed(), portal_passthrough_caches_projection_across_approach(), portal_passthrough_does_not_project_across_vertical_floors(), PortalPassthrough, Default (+3 more)

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.16
Nodes (33): classify_waypoint_kind(), contains_ci(), dist_sq(), dormant_tactical_hack_marker_never_hijacks_capture_or_extraction(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+25 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "contracts.rs"
Cohesion: 0.11
Nodes (17): FrameAbilityToggles, FrameKind, FrameSourceMode, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames() (+9 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.14
Nodes (25): OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, Drop, Into, Mutex, Option (+17 more)

### Community 20 - "engine.rs"
Cohesion: 0.05
Nodes (70): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), collect_dynamic_targets(), current_or_last_replay_id(), default_tas_config_disables_operator_and_uses_universal_parkour() (+62 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.29
Nodes (14): ControlPanelProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps, NumericTuneField, ObjectsTabProps, TuneTabProps (+6 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.18
Nodes (37): append_aabb(), append_arc_probes(), append_capsule_wireframe(), append_cross(), append_deviation_geometry(), append_dynamic_obstacles(), append_dynamic_targets(), append_dynamic_targets_emits_geometry_for_npcs_and_combat_target() (+29 more)

### Community 24 - "navmesh_worker.rs"
Cohesion: 0.05
Nodes (62): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+54 more)

### Community 25 - "Geometry"
Cohesion: 0.16
Nodes (33): combo_risk_margin_s(), corner_clearance_with_dynamics(), corridor_hits_blocking_dynamic(), greedy_string_pull(), greedy_string_pull_narrow_lanes(), has_floor_along_walk(), heuristic_s(), lateral_wall_clearance() (+25 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.20
Nodes (11): cli_arg_value(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result (+3 more)

### Community 27 - "DetourNavMesh"
Cohesion: 0.09
Nodes (21): c_void, bake_tile(), DetourNavMesh, link_cost_trampoline(), RawTileData, Drop, LinkCostFn, Mutex (+13 more)

### Community 28 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (44): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+36 more)

### Community 29 - "escape.rs"
Cohesion: 0.09
Nodes (33): RespawnPit, airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint(), doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions() (+25 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.09
Nodes (37): FLAT_TABS, NAV_GROUPS, NavGroupDef, NavTabDef, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon() (+29 more)

### Community 31 - "TasPlanner"
Cohesion: 0.09
Nodes (35): air_field_does_not_thrash_near_local_goal(), ballistic_action_dir_xz(), ballistic_grounded_mismatch(), ballistic_mpc_commits_while_sprint_re_evaluates_each_tick(), ballistic_wall_hit(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), commitment_duration_s(), ControlDirective (+27 more)

### Community 32 - "replay.rs"
Cohesion: 0.13
Nodes (43): aggregate_batch(), analyze_frames(), analyze_frames_with_geometry(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport, current_git_rev(), d3_pos() (+35 more)

### Community 33 - "dev_api.rs"
Cohesion: 0.11
Nodes (32): apply_ctrl(), apply_tune_patch(), audit_route_3d(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+24 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.09
Nodes (36): d3(), Local3DPath, IndoorCorridorQuery, plan_indoor_corridor(), plan_indoor_corridor_with_cfg(), Option, center_walking_corners(), mark_respawn_pits() (+28 more)

### Community 35 - "HeightMapGrid"
Cohesion: 0.17
Nodes (7): find_forward_cave_portal(), HeightMapGrid, nominal_surface_y(), overhead_ceiling_clearance(), Option, TerrainSkyRouter, dxz()

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.07
Nodes (82): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+74 more)

### Community 40 - "GuardTier"
Cohesion: 0.40
Nodes (3): constraints_across_tiers_merge_strictest_flags(), StubGuard, GuardTier

### Community 41 - "generate_for_medium"
Cohesion: 0.14
Nodes (25): AbilityBuildParams, Default, Self, CommitmentState, allows_operator_profile(), approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked(), detect_medium(), generate_for_medium() (+17 more)

### Community 42 - ".new"
Cohesion: 0.14
Nodes (21): BufWriter, analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), append_only_writer_recovers_after_crash_truncation(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint() (+13 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (27): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+19 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "replay_inspector.rs"
Cohesion: 0.19
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 46 - "audit_corridor_clips"
Cohesion: 0.15
Nodes (29): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), inspect_recent_traps(), load_wfs3(), pure_warframe_r45_ukko_suite(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf (+21 more)

### Community 47 - "abilities.rs"
Cohesion: 0.10
Nodes (6): DesyncCorrection, DesyncObserver, Option, step_kdrive_turn(), wrap_pi(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount()

### Community 48 - "ReachabilityTable"
Cohesion: 0.20
Nodes (11): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+3 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.11
Nodes (19): clear_los_range_m(), find_wormhole_target(), AirField, step_archwing_6dof(), step_tailwind_dash(), step_mpc_branch(), norm2(), norm3() (+11 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.12
Nodes (22): should_use_sky_field(), build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), GroundTrack, has_terrain_heightfield(), inv_scale_point() (+14 more)

### Community 51 - "tas_arbiter.rs"
Cohesion: 0.11
Nodes (26): ability_scan(), action_ground_dir_xz(), allow_operator_defaults_false_and_toggles(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, base_tick(), calm_move_dir() (+18 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (23): above_cut(), append_ab_route_geometry(), append_parabolic_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings, NavMeshOverlayState (+15 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.11
Nodes (35): aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial(), price_parkour_link() (+27 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.12
Nodes (21): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), Default, LocomotionPolicy, Map (+13 more)

### Community 55 - "movement_diagnosis.rs"
Cohesion: 0.25
Nodes (16): build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger(), diag_3_wedged_under_1_1m_overhang_escapes() (+8 more)

### Community 56 - ".name"
Cohesion: 0.15
Nodes (4): AttachGuard, CinematicGuard, DesyncGuard, DownedGuard

### Community 58 - "LocomotionCtx"
Cohesion: 0.13
Nodes (6): LocomotionCtx, NavDirectionSource, Default, FrameKind, LocomotionPolicy, Self

### Community 59 - "IndoorNavMesh"
Cohesion: 0.11
Nodes (16): IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, RwLock, Self, Vec (+8 more)

### Community 60 - "App.tsx"
Cohesion: 0.16
Nodes (30): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+22 more)

### Community 61 - "PreAlignGuard"
Cohesion: 0.21
Nodes (4): PreAlignGuard, Default, Self, StuckGuard

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.07
Nodes (21): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences (+13 more)

### Community 64 - "Warframe Tools"
Cohesion: 0.25
Nodes (7): 1. Модель мира и геометрия, 2. Навигация и поиск пути, 3. Архитектура воркеров и оркестрация, 4. Движение, физика и управление, 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, Warframe Tools

### Community 65 - "SensedEntity"
Cohesion: 0.11
Nodes (30): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+22 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "GuardWorker"
Cohesion: 0.18
Nodes (5): GuardWorker, Send, Sync, BallisticArcGuard, RespawnPitGuard

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 75 - "WorkerId"
Cohesion: 0.16
Nodes (9): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, TransitionPhase (+1 more)

### Community 76 - "ReplayApp"
Cohesion: 0.12
Nodes (20): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+12 more)

### Community 77 - "capability_reader.rs"
Cohesion: 0.35
Nodes (18): classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), dist3(), hierarchy_matches_any(), InteractiveMarkerKind, is_archwing_entity() (+10 more)

### Community 78 - "eelog.rs"
Cohesion: 0.08
Nodes (38): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), dispatch_cinematic_skip_key(), EeLogEvent, EeLogParser, EeLogSession, EeLogState, finish_since() (+30 more)

### Community 80 - "draw_3d_viewport"
Cohesion: 0.18
Nodes (20): add3(), append_player_geometry(), CameraMode, CollisionDisplay, compute_camera_vp(), cross3(), desired_follow_geometry(), dir_from_yaw_pitch() (+12 more)

### Community 81 - "DirectorObservation"
Cohesion: 0.14
Nodes (22): bounty_tier_slot_norm(), chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom(), MissionDirector (+14 more)

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 83 - "Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)"
Cohesion: 0.10
Nodes (19): 1.1 Exact Counts Across Post-ADR-0021 Replays (4 runs, `N = 270` rebuilds), 1.2 Root Causes of `target_shifted` (45.9% of all rebuilds), 1.3 Root Causes of `off_path` (31.9% of all rebuilds), 1.4 Secondary Rebuild Reasons (22.2% combined), 1. Breakdown of `CorridorRebuildReason` (`route_refreshes`: 63–109/run), 2.1 Quantified Breakdown Across All 5 Replays (`N = 39` triggers), 2.2 Why Chained Escapes Happen (`41.0%` of all triggers), 2. Breakdown of `Escape Trigger` (`backtracks`: 2–17/run) (+11 more)

### Community 85 - "InputLeaseOwner"
Cohesion: 0.08
Nodes (24): focus_guard_immediately_aborts_highest_other_owner(), InputBackend, InputLeaseManager, InputLeaseManager<B>, InputLeaseManager<Win32InputBackend>, key_to_scancode(), KeyIn, MockBackend (+16 more)

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 87 - "GuardVerdict"
Cohesion: 0.22
Nodes (4): GuardOverrideAction, GuardVerdict, String, HashSet

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.15
Nodes (9): BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker, InteractiveBarrier (+1 more)

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.15
Nodes (20): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+12 more)

### Community 90 - "launcher_worker.rs"
Cohesion: 0.10
Nodes (26): box_at(), classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick (+18 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.16
Nodes (6): capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.17
Nodes (24): rgba_frame_to_rgb_image_preserves_channels(), RgbaFrame, resolve_endless_vote_buttons(), analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons (+16 more)

### Community 93 - "TasAction"
Cohesion: 0.08
Nodes (36): Self, action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, brake_double_jump_not_penalized_as_horizontal_parkour_impulse_near_interact(), chasm_penalty(), clamped_action_dt() (+28 more)

### Community 94 - "root_cause.rs"
Cohesion: 0.22
Nodes (10): aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn, Option, String (+2 more)

### Community 95 - "arbiter_scurve.rs"
Cohesion: 0.13
Nodes (12): CursorModeStepOutput, pose_basis_from_matrix(), Default, Option, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput, TransitionGate (+4 more)

### Community 96 - "locomotion_workers_tests.rs"
Cohesion: 0.31
Nodes (12): archwing_and_sharkwing_6dof_workers_contract(), base_indoor_ctx(), base_landscape_ctx(), coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources(), coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing(), gauss_modifier_holds_key_1_and_cancels_before_sharp_turn(), kdrive_worker_turns_jumps_and_dismounts_near_cave(), operator_worker_contract_entry_exit_and_void_sling() (+4 more)

### Community 97 - "Iso"
Cohesion: 0.14
Nodes (44): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_sphere(), cross(), dot() (+36 more)

### Community 98 - "replay_cmd.rs"
Cohesion: 0.20
Nodes (22): args(), dyn_obs_near(), fmt_keys(), fmt_opt_m(), handle_replay_cmd(), handle_replay_cmd_with_store(), replay_events_merges_incidents_and_filters_by_kind(), replay_report_hotspots_diff_and_batch_include_root_causes_and_3d_metrics() (+14 more)

### Community 99 - "minigames.rs"
Cohesion: 0.06
Nodes (53): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+45 more)

### Community 100 - "Self"
Cohesion: 0.17
Nodes (7): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Self

### Community 102 - "ocr_worker.py"
Cohesion: 0.18
Nodes (21): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+13 more)

### Community 103 - "WorkerAction"
Cohesion: 0.12
Nodes (9): Vec, SharkwingWorker, Option, WorkerAction, Option, Vec, Option, Vec (+1 more)

### Community 105 - "capture.rs"
Cohesion: 0.10
Nodes (21): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_client_roi(), capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), find_warframe_window(), gdi_capture_count() (+13 more)

### Community 106 - "InteractiveMarker"
Cohesion: 0.33
Nodes (10): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities(), RwLock (+2 more)

### Community 107 - "AbilityHotkey"
Cohesion: 0.14
Nodes (5): Option, AbilityHotkey, OperatorWorker, Option, Vec

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "ReplayStore"
Cohesion: 0.16
Nodes (17): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+9 more)

### Community 110 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 114 - ".new"
Cohesion: 0.17
Nodes (16): camera_collision_blocks_follow_and_freefly_from_entering_walls_and_fov_is_wider(), ceiling_cut_filters_geometry_above_player_plus_height(), compute_camera_vp_handles_all_three_modes(), GlRenderer, mul_mat4_vec4(), pick_at_screen_pos_hits_shape_and_misses_empty_space(), Context, Result (+8 more)

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.24
Nodes (12): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), exterminate_objective_npc_uses_sustained_360_priority_tracking_and_fires(), ground_wasd_rotates_with_sideways_camera(), live_handshake_prevents_same_frame_flick_cancellation() (+4 more)

### Community 117 - "PhysicsModel"
Cohesion: 0.15
Nodes (13): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+5 more)

### Community 118 - "planners/safety.rs"
Cohesion: 0.18
Nodes (17): default_parkour_reachability(), carry_horizon_separates_roll_6_5m_and_bj_13m_bands(), corridor_hazard_in_band(), CorridorSafetyEnvelope, door_leaf_threshold_is_consistent_between_envelope_generators_and_mpc(), dynamic_obstacle_ahead(), interact_stop_precision_threshold_is_consistent_at_14_5m_and_beyond(), is_near_combat() (+9 more)

### Community 120 - "GuardContext"
Cohesion: 0.29
Nodes (7): GuardContext, GuardOrchestrator, Box, Default, Option, Self, Vec

### Community 121 - "plan_mpc"
Cohesion: 0.05
Nodes (48): plan_mpc(), bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off() (+40 more)

### Community 123 - "PlanContext"
Cohesion: 0.17
Nodes (11): generate(), Vec, generate(), Vec, PlanContext, Option, generate(), Vec (+3 more)

### Community 124 - "LoadoutPolicyDto"
Cohesion: 0.22
Nodes (7): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams, WalkCounters

### Community 125 - "Option"
Cohesion: 0.33
Nodes (10): draw_3d_hud_overlay(), draw_dynamic_target_labels(), invert_mat4(), project_to_screen(), Option, sub3(), unproject_ndc(), Rect (+2 more)

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - "ReplaySession"
Cohesion: 0.24
Nodes (4): nearest_point_on_route(), nearest_point_on_route_projects_onto_segments(), ReplaySession, Option

### Community 129 - "save_ocr_image"
Cohesion: 0.24
Nodes (10): append_ocr_log(), ocr_logging_writes_png_and_appends_ok_and_error_jsonl_records(), OcrLogEntry, prune_old_ocr_triplets(), prune_old_ocr_triplets_removes_oldest_calls_and_preserves_jsonl_and_other_files(), Option, Path, PathBuf (+2 more)

### Community 130 - "TasMpcPlan"
Cohesion: 0.24
Nodes (11): detect_grounded(), is_escape_plan(), is_horizontal_escape(), MovementCore, MovementTickDirective, MovementTickInput, LocomotionPolicy, Option (+3 more)

### Community 131 - "State"
Cohesion: 0.23
Nodes (7): ArchwingWorker, LocomotionWorker, ParkourModifierWorker, Send, Sync, NovaWorker, State

### Community 132 - "WfQueryFilter"
Cohesion: 0.27
Nodes (8): WfQueryFilter, m_cb, m_user_data, dtMeshTile, dtPoly, dtPolyRef, dtQueryFilter, WfLinkCostCallback

### Community 133 - "AStarNode"
Cohesion: 0.28
Nodes (6): AStarNode, Eq, Ord, Ordering, PartialEq, PartialOrd

### Community 134 - "movement_core_tests.rs"
Cohesion: 0.25
Nodes (15): ballistic_commitment_aborts_immediately_on_close_block_and_wall_hit(), ballistic_commitment_aborts_on_medium_grounded_mismatch_and_interact_stop_shift(), ballistic_parkour_commits_across_50ms_ticks_until_window_expires(), close_combat_triggers_350ms_post_combat_settle_window(), default_input(), disallow_operator_masks_heuristic_in_operator_and_blocks_transference_and_scan5(), elevator_ride_holds_position_inside_cabin_without_drifting_out(), horizontal_escape_triggers_600ms_post_escape_impulse_suppression() (+7 more)

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.20
Nodes (9): WfNavPoly, area, poly_ref, vert_count, verts, WfStraightPathStep, is_offmesh_link, link_user_id (+1 more)

### Community 136 - "GaussWorker"
Cohesion: 0.29
Nodes (3): GaussWorker, Option, Vec

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 138 - "wfs3_navmesh_bench.rs"
Cohesion: 0.32
Nodes (13): bench_indoor_navmesh_candidate(), bench_local_3d_baseline(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+5 more)

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "VoltWorker"
Cohesion: 0.29
Nodes (3): Option, Vec, VoltWorker

### Community 141 - "CapabilitySnapshot"
Cohesion: 0.33
Nodes (7): classifies_all_six_warframes_and_generic_fallback(), default_capability_snapshot(), detects_carryable_attachment_and_nullifier_bubble_proximity(), sense_capabilities_from_objects(), sense_capabilities_from_snapshot(), senses_archwing_kdrive_and_operator_vehicles(), CapabilitySnapshot

### Community 142 - "WfBorderEdge"
Cohesion: 0.40
Nodes (5): WfBorderEdge, a, b, outward_xz, poly_ref

### Community 143 - "matrix_from_yaw_pitch"
Cohesion: 0.26
Nodes (9): idle_slew_after_gap_does_not_inject_single_frame_backlog_spike(), matrix_from_yaw_pitch(), flat_bullet_jump_pre_align_cone_tightens_to_9_deg_and_6_deg_in_narrow_corridor(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), pre_aligning_keeps_wasd_and_shift_on_open_ground_and_releases_both_at_close_wall(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle() (+1 more)

### Community 144 - "wf_bake_tile"
Cohesion: 0.67
Nodes (3): wf_bake_tile(), WfBakeConfig, WfOffMeshLink

### Community 146 - "OpenItem"
Cohesion: 0.25
Nodes (7): OpenItem, Eq, Ord, Ordering, PartialEq, PartialOrd, Self

### Community 147 - "ParkourWorker"
Cohesion: 0.20
Nodes (3): ParkourWorker, Option, Vec

### Community 148 - "TitaniaWorker"
Cohesion: 0.20
Nodes (3): Option, Vec, TitaniaWorker

### Community 149 - "WukongWorker"
Cohesion: 0.20
Nodes (3): Option, Vec, WukongWorker

### Community 152 - "KDriveWorker"
Cohesion: 0.22
Nodes (3): KDriveWorker, Option, Vec

### Community 153 - "LocomotionStateDto"
Cohesion: 0.50
Nodes (4): LocomotionStateDto, FrameKind, LocomotionPolicy, VehicleKind

### Community 154 - "perspective_and_look_at_project_center_target_to_origin_ndc"
Cohesion: 0.67
Nodes (3): mul_mat4(), perspective_and_look_at_project_center_target_to_origin_ndc(), perspective_mat4()

### Community 157 - "navigation_corridor_tests.rs"
Cohesion: 0.60
Nodes (3): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall()

### Community 158 - "execute_reload"
Cohesion: 0.67
Nodes (3): execute_reload(), ReloadRequest, ReloadResponse

## Knowledge Gaps
- **200 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+195 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **10 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `air_field.rs`, `physx.rs`, `movement_core_tests.rs`, `wfs3_navmesh_bench.rs`, `geometry_audit.rs`, `HudWaypointStabilizer`, `tas_combat.rs`, `replay_3d.rs`, `navmesh_worker.rs`, `navigation_corridor_tests.rs`, `escape.rs`, `dev_api.rs`, `indoor_navmesh_router_tests.rs`, `HeightMapGrid`, `generate_for_medium`, `audit_corridor_clips`, `TasWorldRef`, `landscape/mod.rs`, `navmesh_overlay.rs`, `generate_parkour_links`, `movement_diagnosis.rs`, `IndoorNavMesh`, `draw_3d_viewport`, `TasAction`, `Iso`, `planners/safety.rs`, `plan_mpc`?**
  _High betweenness centrality (0.136) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `Geometry` to `replay.rs`, `dev_api.rs`, `air_field.rs`, `level_render.rs`, `indoor_navmesh_router_tests.rs`, `physx.rs`, `Iso`, `geometry_audit.rs`, `.new`, `audit_corridor_clips`, `TasWorldRef`, `engine.rs`, `planners/safety.rs`, `replay_3d.rs`, `AsyncReplayWriter`, `TasPlanner`?**
  _High betweenness centrality (0.046) - this node is a cross-community bridge._
- **Why does `SceneDump` connect `AsyncReplayWriter` to `replay.rs`, `ReplaySession`, `dev_proto.rs`, `physx.rs`, `geometry_audit.rs`, `.new`, `draw_3d_viewport`, `engine.rs`, `replay_3d.rs`, `WorldBarrierWorker`, `Geometry`?**
  _High betweenness centrality (0.040) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _200 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `air_field.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.0975609756097561 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
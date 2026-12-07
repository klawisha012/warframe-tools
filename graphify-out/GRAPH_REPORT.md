# Graph Report - warframe-tools  (2026-12-07)

## Corpus Check
- 173 files · ~328,304 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 3828 nodes · 10123 edges · 146 communities (137 shown, 9 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 369 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `4f59e4ff`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- air_field.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- src-tauri/src/lib.rs
- capability_reader.rs
- types.ts
- CapabilityModel
- execute_ui_ocr
- reader.rs
- geometry_audit.rs
- .step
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
- planners/safety.rs
- ReachabilityTable
- DynamicObstacle
- warframe-tas/src/main.rs
- DetourNavMesh
- capability_model_tests.rs
- escape.rs
- TabViews.tsx
- TasPlanner
- String
- dev_api.rs
- indoor_navmesh_router_tests.rs
- triangulate.rs
- vitals.rs
- devDependencies
- live.rs
- GuardContext
- generate_for_medium
- replay.rs
- modal_worker.rs
- compilerOptions
- SceneDump
- SCurveCameraArbiter
- abilities.rs
- AsyncReplayWriter
- TasWorldRef
- landscape/mod.rs
- State
- navmesh_overlay.rs
- generate_parkour_links
- UnifiedTasConfig
- movement_diagnosis.rs
- GuardWorker
- FakeMem
- WorkerAction
- plan_mpc
- App.tsx
- PreAlignGuard
- tauri.conf.json
- ARCHITECTURE.md
- Warframe Tools
- SensedEntity
- permissions
- PhysicsModel
- guard_orchestrator_tests.rs
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- WorkerId
- CapabilitySnapshot
- FastPose
- eelog.rs
- triage-labels.md
- replay_3d.rs
- DirectorObservation
- Process
- Root-Cause Analysis: `route_refreshes`, `Escape Trigger`, `wall_hits` & `wall_clips` in Indoor 3D Navigation (`ukko` Replays)
- InputLeaseOwner
- Domain Docs
- workers.rs
- WorldBarrierWorker
- wf_recast_shim.cpp
- launcher_worker.rs
- director_tests.rs
- ui_vision.rs
- TasAction
- root_cause.rs
- Shared
- locomotion_workers_tests.rs
- TasInputFrame
- .default
- minigames.rs
- arbiter_scurve.rs
- ocr_worker.py
- replay_inspector.rs
- capture.rs
- navmesh_worker.rs
- ParkourWorker
- test_sig_scanner.py
- RgbaFrame
- Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`
- ExportTests
- cs2_export.py
- 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)
- WukongWorker
- entity_dump.py
- tas_arbiter_combat_tests.rs
- LocomotionCtx
- ProcessDiscoveryTests
- GuardOrchestrator
- TitaniaWorker
- LoadoutPolicyDto
- AbilityHotkey
- tas_abilities_tests.rs
- guards/mod.rs
- RcGuard
- tas_core_tests.rs
- tas_arbiter.rs
- TasMpcPlan
- Geometry
- WfQueryFilter
- .default
- movement_core_tests.rs
- wf_recast_shim.h
- NovaWorker
- WfBakeConfig
- wfs3_navmesh_bench.rs
- WfOffMeshLink
- normalizeStateResponse
- matrix_from_yaw_pitch
- wf_bake_tile
- IndoorNavMesh
- WfNavPoly

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 143 edges
2. `TasWorldRef` - 55 edges
3. `TasAction` - 54 edges
4. `DecisionFrame` - 51 edges
5. `plan_mpc()` - 49 edges
6. `TasPlanner` - 47 edges
7. `LocomotionCtx` - 47 edges
8. `AgentState` - 47 edges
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

## Communities (146 total, 9 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.14
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "air_field.rs"
Cohesion: 0.09
Nodes (15): dot3(), dynamic_edge_penalty(), LandscapeGuidance, NavigationCorridor, normalize3(), Option, Self, Vec (+7 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.09
Nodes (49): execute_raycast(), execute_reload(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse (+41 more)

### Community 4 - "src-tauri/src/lib.rs"
Cohesion: 0.19
Nodes (13): AppHandle, apply_overlay_mode(), get_daemon_port(), ModeChangedPayload, OverlayState, parse_daemon_port(), AtomicBool, Option (+5 more)

### Community 5 - "capability_reader.rs"
Cohesion: 0.26
Nodes (22): classifies_all_six_warframes_and_generic_fallback(), classify_frame_kind(), classify_hack_faction(), classify_interactive_marker(), contains_ci(), detects_carryable_attachment_and_nullifier_bubble_proximity(), dist3(), hierarchy_matches_any() (+14 more)

### Community 6 - "types.ts"
Cohesion: 0.08
Nodes (25): LocomotionTab(), FrameAbilityToggles, FrameKind, FrameSourceMode, FrameToggleField, frameToToggleField(), frameToTuneKey(), FrameTuneKey (+17 more)

### Community 7 - "CapabilityModel"
Cohesion: 0.12
Nodes (13): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, AirField, Default, LocomotionPolicy (+5 more)

### Community 8 - "execute_ui_ocr"
Cohesion: 0.18
Nodes (17): append_ocr_log(), audit_route_3d(), execute_ui_ocr(), ocr_logging_writes_png_and_appends_ok_and_error_jsonl_records(), ocr_triplet_names(), OcrLogEntry, prune_old_ocr_triplets(), prune_old_ocr_triplets_removes_oldest_calls_and_preserves_jsonl_and_other_files() (+9 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "geometry_audit.rs"
Cohesion: 0.10
Nodes (47): box_tris(), fmt_clearance(), fmt_opt_m(), handle_replay_audit(), handle_replay_plan(), handle_replay_raycast(), replay_audit_and_raycast_cli_work_in_text_and_json_modes(), Option (+39 more)

### Community 11 - ".step"
Cohesion: 0.20
Nodes (8): ability_scan(), action_ground_dir_xz(), compute_ground_wasd(), impulse_direction(), KeySequencer, nonzero_dir(), Option, Vec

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
Cohesion: 0.12
Nodes (16): FrameAbilityToggles, FrameKind, FrameSourceMode, HackFaction, HackMode, keybinds_subset_parser_reads_overrides_and_ignores_comments(), KeybindsConfig, locomotion_policy_defaults_disable_operator_and_enable_all_frames() (+8 more)

### Community 18 - "ocr_worker.rs"
Cohesion: 0.13
Nodes (25): OcrWorkerBox, OcrWorkerRequest, OcrWorkerResponse, PaddleOcrWorker, Drop, Into, Mutex, Option (+17 more)

### Community 20 - "engine.rs"
Cohesion: 0.06
Nodes (56): adr0021_wiring_unifies_close_block_threshold_and_forwards_rebuild_reason(), build_replay_records(), build_scene_dump(), collect_dynamic_targets(), current_or_last_replay_id(), directive_slot(), EngineHandles, ExportWorldJob (+48 more)

### Community 21 - "OverlaySnapshot"
Cohesion: 0.21
Nodes (17): ControlPanelProps, formatLocomotionLabel(), HudBadge(), HudBadgeProps, AutorunTabProps, CombatTabProps, LiveInspectorProps, LocomotionTabProps (+9 more)

### Community 22 - "tas_combat.rs"
Cohesion: 0.18
Nodes (20): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+12 more)

### Community 23 - "planners/safety.rs"
Cohesion: 0.18
Nodes (17): default_parkour_reachability(), carry_horizon_separates_roll_6_5m_and_bj_13m_bands(), corridor_hazard_in_band(), CorridorSafetyEnvelope, door_leaf_threshold_is_consistent_between_envelope_generators_and_mpc(), dynamic_obstacle_ahead(), interact_stop_precision_threshold_is_consistent_at_14_5m_and_beyond(), is_near_combat() (+9 more)

### Community 24 - "ReachabilityTable"
Cohesion: 0.20
Nodes (11): fill_interior_gaps(), ReachabilityCapabilities, ReachabilityTable, ReachCombo, ReachEntry, record_cell(), Default, Option (+3 more)

### Community 25 - "DynamicObstacle"
Cohesion: 0.06
Nodes (74): inspect_162_sec_m2_m3(), inspect_r1_r3_wfs3(), inspect_recent_traps(), load_wfs3(), pure_warframe_r45_ukko_suite(), real_wfs3_ukko_hotspots_and_full_course(), Option, PathBuf (+66 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.20
Nodes (11): cli_arg_value(), install_panic_hook(), instance_lock_blocks_second_holder_until_dropped(), InstanceLock, main(), Drop, Option, Result (+3 more)

### Community 27 - "DetourNavMesh"
Cohesion: 0.08
Nodes (22): c_void, bake_tile(), DetourNavMesh, link_cost_trampoline(), RawTileData, Drop, LinkCostFn, Mutex (+14 more)

### Community 28 - "capability_model_tests.rs"
Cohesion: 0.12
Nodes (8): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), landscape_kdrive_fallback_obstacle_jump_turn_radius_and_dismount(), Vec, underwater_sharkwing_and_universal_parkour_remain_available_when_all_toggles_off()

### Community 29 - "escape.rs"
Cohesion: 0.13
Nodes (32): airborne_escape_uses_double_jump_or_air_roll_instead_of_sprint(), doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), escape_solver_rotates_away_from_repeated_failed_maneuver(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject (+24 more)

### Community 30 - "TabViews.tsx"
Cohesion: 0.09
Nodes (34): FLAT_TABS, NAV_GROUPS, NavGroupDef, NavTabDef, CloseIcon(), CompassIcon(), CrosshairIcon(), FlameIcon() (+26 more)

### Community 31 - "TasPlanner"
Cohesion: 0.09
Nodes (37): air_field_does_not_thrash_near_local_goal(), ballistic_action_dir_xz(), ballistic_grounded_mismatch(), ballistic_mpc_commits_while_sprint_re_evaluates_each_tick(), ballistic_wall_hit(), closed_door_leaf_does_not_emit_legacy_door_wait_intercept(), commitment_duration_s(), ControlDirective (+29 more)

### Community 32 - "String"
Cohesion: 0.12
Nodes (26): BufWriter, append_only_writer_recovers_after_crash_truncation(), current_git_rev(), decision_frame_worker_guard_telemetry_legacy_and_wfr1_roundtrip(), dual_pool_rotation_preserves_anomalies(), dummy_scene(), dyn_targets_fingerprint(), dynamic_obstacles_fingerprint() (+18 more)

### Community 33 - "dev_api.rs"
Cohesion: 0.12
Nodes (30): apply_ctrl(), apply_tune_patch(), build_objects(), build_trace_events(), build_trace_report(), build_trace_summary(), build_tune_map(), build_world() (+22 more)

### Community 34 - "indoor_navmesh_router_tests.rs"
Cohesion: 0.10
Nodes (36): plan_indoor_corridor(), center_walking_corners(), mark_respawn_pits(), plan_indoor_navmesh(), plan_indoor_navmesh_with_pricer(), B, Option, Vec (+28 more)

### Community 35 - "triangulate.rs"
Cohesion: 0.12
Nodes (47): append_box(), append_capsule(), append_convex(), append_height(), append_mesh(), append_sphere(), cross(), dot() (+39 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "devDependencies"
Cohesion: 0.06
Nodes (32): dependencies, solid-js, @tauri-apps/api, devDependencies, jsdom, @solidjs/testing-library, tailwindcss, @tailwindcss/vite (+24 more)

### Community 39 - "live.rs"
Cohesion: 0.05
Nodes (104): append_run_log(), best_logged_duration(), build_compare_report(), handle_compare_cmd(), handle_compare_with_path(), Option, Path, PathBuf (+96 more)

### Community 40 - "GuardContext"
Cohesion: 0.22
Nodes (5): GuardContext, Default, Option, GuardVerdict, String

### Community 41 - "generate_for_medium"
Cohesion: 0.14
Nodes (25): AbilityBuildParams, Default, Self, CommitmentState, allows_operator_profile(), approach_interact_suppresses_flat_bj_and_operator_exits_when_blocked(), detect_medium(), generate_for_medium() (+17 more)

### Community 42 - "replay.rs"
Cohesion: 0.12
Nodes (43): aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_frames_with_geometry(), analyze_frames_with_geometry_classifies_wall_clip_and_legacy_tile_id_deserializes(), analyze_replay_dir(), analyze_replay_dir_with_geometry(), BatchReport (+35 more)

### Community 43 - "modal_worker.rs"
Cohesion: 0.10
Nodes (28): EndlessVoteResolution, evaluate_modal_frame(), modal_worker_clamps_poll_hz_to_60_120_and_performs_zero_captures_when_idle(), modal_worker_detects_endless_vote_across_16x9_and_21x9_and_parks_when_cleared(), modal_worker_falls_back_with_incident_flag_on_unreadable_endless_vote_frames(), ModalVisionSnapshot, ModalVisionWorker, paint_disc_vh() (+20 more)

### Community 44 - "compilerOptions"
Cohesion: 0.11
Nodes (18): compilerOptions, allowSyntheticDefaultImports, esModuleInterop, isolatedModules, jsx, jsxImportSource, module, moduleResolution (+10 more)

### Community 45 - "SceneDump"
Cohesion: 0.21
Nodes (15): TraceSample, binary_wfs3_scene_dump_roundtrips_3d_geometry_and_dynamic_primitives(), Fn, Option, Path, Result, Self, String (+7 more)

### Community 46 - "SCurveCameraArbiter"
Cohesion: 0.16
Nodes (5): CursorModeStepOutput, Default, SCurveCameraArbiter, SCurveConfig, SCurveStepOutput

### Community 47 - "abilities.rs"
Cohesion: 0.11
Nodes (4): DesyncCorrection, DesyncObserver, Option, wrap_pi()

### Community 48 - "AsyncReplayWriter"
Cohesion: 0.07
Nodes (33): AtomicU32, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene(), ReplayEvent, ReplaySender (+25 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.11
Nodes (17): clear_los_range_m(), find_wormhole_target(), AirField, step_archwing_6dof(), chasm_penalty(), norm3(), Default, Option (+9 more)

### Community 50 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (35): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+27 more)

### Community 51 - "State"
Cohesion: 0.16
Nodes (9): LocomotionWorker, ParkourModifierWorker, Send, Sync, Option, Vec, step_tailwind_dash(), ZephyrWorker (+1 more)

### Community 52 - "navmesh_overlay.rs"
Cohesion: 0.15
Nodes (23): above_cut(), append_ab_route_geometry(), append_parabolic_link(), BakedPayload, BakerHandle, build_static_overlay_buffers(), NavMeshOverlaySettings, NavMeshOverlayState (+15 more)

### Community 53 - "generate_parkour_links"
Cohesion: 0.15
Nodes (26): aerial_caps(), BorderSample, ceiling_y(), classify_and_verify(), combo_risk_margin_s(), generate_parkour_links(), price_aerial(), price_parkour_link() (+18 more)

### Community 54 - "UnifiedTasConfig"
Cohesion: 0.12
Nodes (21): clamping_bounds_are_identical_between_toml_and_json(), ConfigVal, ConfigVal<'a>, invalid_and_unknown_inputs_are_rejected_without_corrupting_state(), json_map(), Default, LocomotionPolicy, Map (+13 more)

### Community 55 - "movement_diagnosis.rs"
Cohesion: 0.25
Nodes (16): build_void_corridor_with_doorways(), diag_10_portal_doorway_passthrough_never_orbits_threshold(), diag_11_multi_level_room_uses_climbable_tiers_not_impossible_12m_jump(), diag_12_airborne_over_shaft_top_lands_on_upper_deck_never_drops_15m(), diag_13_portal_passthrough_never_flips_180_after_crossing(), diag_1_corridor_parkour_speed_and_chaining(), diag_2_high_drop_landing_cancel_no_stagger(), diag_3_wedged_under_1_1m_overhang_escapes() (+8 more)

### Community 56 - "GuardWorker"
Cohesion: 0.12
Nodes (11): GuardWorker, Send, Sync, AttachGuard, CinematicGuard, DesyncGuard, DownedGuard, FocusGuard (+3 more)

### Community 58 - "WorkerAction"
Cohesion: 0.10
Nodes (10): Vec, SharkwingWorker, GaussWorker, Option, Vec, Option, WorkerAction, Option (+2 more)

### Community 59 - "plan_mpc"
Cohesion: 0.19
Nodes (16): plan_mpc(), adaptive_tapered_beam_expands_to_depth_3_on_elevated_balcony_with_railing(), adaptive_tapered_beam_soft_budget_zero_only_aborts_d2_and_preserves_depth_2(), adaptive_tapered_beam_stays_at_depth_2_on_flat_hallway(), adaptive_tapered_beam_triggers_on_chasm_and_setup_actions(), ballistic_carry_horizon_suppresses_flat_bullet_jump_before_corner_and_narrowing(), extraction_curb_with_back_wall_high_speed_scale_must_not_retreat_or_reject_escape(), plan_mpc_approaches_downed_interact_stop_directly_without_orbiting() (+8 more)

### Community 60 - "App.tsx"
Cohesion: 0.20
Nodes (26): buildDaemonBaseUrl(), DEFAULT_DAEMON_PORT, fetchObjects(), fetchRouteAudit(), fetchState(), fetchTune(), finiteNumber(), normalizeTuneResponse() (+18 more)

### Community 61 - "PreAlignGuard"
Cohesion: 0.25
Nodes (4): PreAlignGuard, Default, Self, StuckGuard

### Community 62 - "tauri.conf.json"
Cohesion: 0.13
Nodes (14): app, security, windows, withGlobalTauri, build, devUrl, frontendDist, bundle (+6 more)

### Community 63 - "ARCHITECTURE.md"
Cohesion: 0.06
Nodes (24): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard), ADR-0022: Гибридная архитектура воркеров, Guard Orchestrator и единый Input Lease, Consequences (+16 more)

### Community 64 - "Warframe Tools"
Cohesion: 0.25
Nodes (7): 1. Модель мира и геометрия, 2. Навигация и поиск пути, 3. Архитектура воркеров и оркестрация, 4. Движение, физика и управление, 5. Бой, директор миссий и интерфейсы, 6. Реплеи и диагностика, Warframe Tools

### Community 65 - "SensedEntity"
Cohesion: 0.11
Nodes (30): is_blocking_pressure_plate(), is_boss_target(), is_bounty_explore_marker(), is_bounty_npc(), is_capture_downed(), is_capture_live(), is_demolisher(), is_destructible_grate() (+22 more)

### Community 66 - "permissions"
Cohesion: 0.17
Nodes (11): description, identifier, permissions, $schema, windows, core:default, core:window:allow-set-ignore-cursor-events, core:window:allow-set-size (+3 more)

### Community 67 - "PhysicsModel"
Cohesion: 0.15
Nodes (13): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+5 more)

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
Cohesion: 0.17
Nodes (9): CoordinatorTickOutput, LocomotionCoordinator, Box, Default, Option, Self, Vec, TransitionPhase (+1 more)

### Community 76 - "CapabilitySnapshot"
Cohesion: 0.23
Nodes (14): cap_cell(), classifies_interactive_markers_and_publishes_global_snapshot(), default_capability_snapshot(), InteractiveMarker, latest_capabilities(), latest_interactive_markers(), markers_cell(), publish_live_capabilities() (+6 more)

### Community 77 - "FastPose"
Cohesion: 0.42
Nodes (5): Option, TransitionGate, TransitionKind, TransitionStepOutput, FastPose

### Community 78 - "eelog.rs"
Cohesion: 0.08
Nodes (38): arm(), cinematic_skip_routes_through_input_lease_and_respects_priority(), dispatch_cinematic_skip_key(), EeLogEvent, EeLogParser, EeLogSession, EeLogState, finish_since() (+30 more)

### Community 80 - "replay_3d.rs"
Cohesion: 0.05
Nodes (107): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+99 more)

### Community 81 - "DirectorObservation"
Cohesion: 0.15
Nodes (20): bounty_tier_slot_norm(), chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom(), MissionDirector (+12 more)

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

### Community 88 - "WorldBarrierWorker"
Cohesion: 0.16
Nodes (8): RespawnPit, BarrierAction, BarrierEvaluation, ElevatorRide, Option, Self, Vec, WorldBarrierWorker

### Community 89 - "wf_recast_shim.cpp"
Cohesion: 0.15
Nodes (20): wf_navmesh_add_tile(), wf_navmesh_create(), wf_navmesh_destroy(), wf_navmesh_export_tile_borders(), wf_navmesh_export_tile_polys(), wf_navmesh_find_straight_path(), wf_navmesh_has_tile_at(), wf_navmesh_mark_box_area() (+12 more)

### Community 90 - "launcher_worker.rs"
Cohesion: 0.17
Nodes (13): classify_post_node_click(), launcher_errors_when_node_remains_stuck_after_three_clicks(), launcher_navigates_orbiter_to_planet_node_fissure_picker_and_confirm(), launcher_waits_two_planet_scans_before_zooming_out(), launcher_zooms_out_from_wrong_planet_and_retries_node_with_double_click(), LauncherInput, PostNodeClick, Result (+5 more)

### Community 91 - "director_tests.rs"
Cohesion: 0.16
Nodes (6): capture_lifecycle_chase_kill_to_downed_interact_to_extract(), ent(), nearby_elevator_door_control_console_triggers_interact_with_cooldown(), open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue(), passive_exit_pad_never_preempts_capture_target(), priority_order_all_8_atoms_and_lockdown_preempts_extract()

### Community 92 - "ui_vision.rs"
Cohesion: 0.13
Nodes (34): box_at(), analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), edit_distance(), EndlessVoteButtons, extract_corpus_hex_masks() (+26 more)

### Community 93 - "TasAction"
Cohesion: 0.07
Nodes (41): should_cancel_gauss_rush(), step_kdrive_turn(), action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, clamped_action_dt(), gauss_needs_pre_turn_cancel() (+33 more)

### Community 94 - "root_cause.rs"
Cohesion: 0.18
Nodes (12): normalize_action_name(), sector_id_for_pos(), aabb_dist(), classifies_all_ten_root_cause_classes_in_priority_order(), classify_hotspot(), RootCauseEvidence, RootCauseKind, Fn (+4 more)

### Community 95 - "Shared"
Cohesion: 0.23
Nodes (17): global_input_lease(), Mutex, build_route(), build_state(), execute_input(), execute_input_leased(), execute_launch_vision(), execute_screenshot() (+9 more)

### Community 96 - "locomotion_workers_tests.rs"
Cohesion: 0.31
Nodes (12): archwing_and_sharkwing_6dof_workers_contract(), base_indoor_ctx(), base_landscape_ctx(), coordinator_runs_unified_pipeline_for_indoor_and_landscape_sources(), coordinator_transition_gate_confirms_then_backoff_falls_back_to_parkour_and_sharkwing(), gauss_modifier_holds_key_1_and_cancels_before_sharp_turn(), kdrive_worker_turns_jumps_and_dismounts_near_cave(), operator_worker_contract_entry_exit_and_void_sling() (+4 more)

### Community 97 - "TasInputFrame"
Cohesion: 0.36
Nodes (6): pose_basis_from_matrix(), angular_error_to_dir(), calm_move_dir(), camera_basis_from_matrix(), CameraBasis, TasInputFrame

### Community 98 - ".default"
Cohesion: 0.22
Nodes (8): brake_double_jump_not_penalized_as_horizontal_parkour_impulse_near_interact(), door_leaf_and_narrow_doorway_suppress_parkour_impulses_at_d0_and_d1(), fly_through_doorway_prefers_bullet_jump_while_interact_stop_brakes(), Self, suppress_ballistic_impulse_blocks_jumps_during_post_combat_settle(), thin_doorframe_prefers_controlled_sprint_over_bullet_jump(), vertical_balcony_climb_preserved_despite_tight_passage(), wall_margin_penalty_prefers_centered_corridor_over_wall_skimming()

### Community 99 - "minigames.rs"
Cohesion: 0.06
Nodes (53): CipherSolverWorker, ConsoleHackingWorker, ConsoleSolverWorker, corpus_oob_mask(), CorpusClick, CorpusSolution, CorpusSolverWorker, default_corpus_hex_centers() (+45 more)

### Community 100 - "arbiter_scurve.rs"
Cohesion: 0.17
Nodes (8): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), PreAlignDecision, PreAlignGate, PreAlignState, Self, TransitionStatus

### Community 102 - "ocr_worker.py"
Cohesion: 0.18
Nodes (21): Any, _box_color(), _emit(), _handle_request(), _init_engine(), _load_font(), main(), _preprocess_bgr() (+13 more)

### Community 103 - "replay_inspector.rs"
Cohesion: 0.14
Nodes (19): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+11 more)

### Community 105 - "capture.rs"
Cohesion: 0.10
Nodes (19): bitblt_rgba(), BitmapGuard, BitmapInfoHeader, capture_guards_reject_invalid_inputs_without_gdi_calls(), capture_screen_region(), find_warframe_window(), gdi_capture_count(), MemDcGuard (+11 more)

### Community 106 - "navmesh_worker.rs"
Cohesion: 0.05
Nodes (62): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+54 more)

### Community 107 - "ParkourWorker"
Cohesion: 0.20
Nodes (3): ParkourWorker, Option, Vec

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "RgbaFrame"
Cohesion: 0.42
Nodes (4): capture_client_roi(), NormRect, RgbaFrame, Option

### Community 110 - "Исследование: выбор вариантов узла в UI Vision и контракт `wf-overlay`"
Cohesion: 0.14
Nodes (13): 1. Почему `execute_launch_vision` / `classify_post_node_click` не запустил `ukko`, 2. Текущая классификация вариантов в `dev_api.rs` / `ui_vision.rs` и крайние случаи Warframe, 3. Как сейчас передаются и сохраняются настройки (`wf_proto`, `warframe-tas`, `wf-dev`, `wf-overlay`), 4.1. Тип в `crates/wf_proto/src/contracts.rs`, 4.2. Протяжка через протокол и конфиг (минимальный дифф), 4. Рекомендуемый универсальный контракт `NodeVariantPolicy`, Важное уточнение про `TuneParams`, Дефект 1 (главная причина): промах детектора `has_special_variant` (+5 more)

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 113 - "1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`)"
Cohesion: 0.18
Nodes (10): 1.1. Реестр сущностей `wf_mem` (`crates/wf_mem/src/reader.rs`, `capability_reader.rs`, `names.rs`), 1.2. PhysX 4.1 (`crates/wf_spatial/src/physx.rs`, `crates/wf_mem/src/reader.rs`, `world_shims.rs`), 1.3. `InteractiveBarrier` и запись в `WFR1`/`WFS3`, 1. Аудит текущих слоёв чтения (`wf_mem`, PhysX, `InteractiveBarrier`, `WFS3`), 2.1. Последний прогон `tas_1796259327854` (27.3 с, 545 кадров, `focus_lost`, rev `609cf0ef`), 2.2. Прогоны Ukko с `door_or_barrier` у закрытых `DoorLeaf`, 2. Аудит сохранённых реплеев `WFR1`/`WFS3` (Ukko, Бездна Орокин), 3. Что отсутствует и почему нужен `task`-тикет на живой дамп (+2 more)

### Community 114 - "WukongWorker"
Cohesion: 0.22
Nodes (3): Option, Vec, WukongWorker

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

### Community 116 - "tas_arbiter_combat_tests.rs"
Cohesion: 0.23
Nodes (13): arbiter_gates_mouse_once_per_live_frame_and_stabilizes_camera(), base_tick(), box_tris(), combat_does_not_shoot_through_balcony_fence_in_coll_geom(), combat_flick_suppressed_within_two_frames_of_impulse(), combat_priority_and_non_weapon_mode_suppression(), exterminate_objective_npc_uses_sustained_360_priority_tracking_and_fires(), ground_wasd_rotates_with_sideways_camera() (+5 more)

### Community 118 - "LocomotionCtx"
Cohesion: 0.10
Nodes (9): ArchwingWorker, LocomotionCtx, NavDirectionSource, Default, FrameKind, LocomotionPolicy, Self, KDriveWorker (+1 more)

### Community 120 - "GuardOrchestrator"
Cohesion: 0.46
Nodes (4): GuardOrchestrator, Box, Self, Vec

### Community 121 - "TitaniaWorker"
Cohesion: 0.20
Nodes (3): Option, Vec, TitaniaWorker

### Community 122 - "LoadoutPolicyDto"
Cohesion: 0.29
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, state_response_locomotion_backwards_compat_and_roundtrip(), TuneParams

### Community 123 - "AbilityHotkey"
Cohesion: 0.12
Nodes (6): Option, AbilityHotkey, OperatorWorker, Option, Vec, Option

### Community 124 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 127 - "RcGuard"
Cohesion: 0.17
Nodes (11): RcGuard, chf, cset, dmesh, pmesh, solid, rcCompactHeightfield, rcContourSet (+3 more)

### Community 128 - "tas_core_tests.rs"
Cohesion: 0.18
Nodes (15): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_default_disables_operator() (+7 more)

### Community 129 - "tas_arbiter.rs"
Cohesion: 0.14
Nodes (18): allow_operator_defaults_false_and_toggles(), ArbiterTelemetry, ArbiterTickInput, base_tick(), CameraOwner, disallow_operator_blocks_scan_5_in_apply_transition_gate(), disallow_operator_blocks_scan_5_on_combat_need_warframe_weapons(), disallow_operator_blocks_scan_5_on_interact_gates_and_taps_x_when_grounded() (+10 more)

### Community 130 - "TasMpcPlan"
Cohesion: 0.20
Nodes (12): detect_grounded(), is_escape_plan(), is_horizontal_escape(), MovementCore, MovementTickDirective, MovementTickInput, LocomotionPolicy, Option (+4 more)

### Community 131 - "Geometry"
Cohesion: 0.06
Nodes (73): build_l_corridor_geometry(), generate_for_medium_uses_los_lookahead_at_90_deg_turn(), l_turn_90_deg_does_not_cut_through_corner_wall(), blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key() (+65 more)

### Community 132 - "WfQueryFilter"
Cohesion: 0.27
Nodes (8): WfQueryFilter, m_cb, m_user_data, dtMeshTile, dtPoly, dtPolyRef, dtQueryFilter, WfLinkCostCallback

### Community 133 - ".default"
Cohesion: 0.15
Nodes (14): capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), default_tas_config_disables_operator_and_uses_universal_parkour(), downed_capture_target_during_interact_objective_suppresses_combat(), evaluate_live_mission(), infer_carry_kind(), LiveMissionEval, Default (+6 more)

### Community 134 - "movement_core_tests.rs"
Cohesion: 0.25
Nodes (15): ballistic_commitment_aborts_immediately_on_close_block_and_wall_hit(), ballistic_commitment_aborts_on_medium_grounded_mismatch_and_interact_stop_shift(), ballistic_parkour_commits_across_50ms_ticks_until_window_expires(), close_combat_triggers_350ms_post_combat_settle_window(), default_input(), disallow_operator_masks_heuristic_in_operator_and_blocks_transference_and_scan5(), elevator_ride_holds_position_inside_cabin_without_drifting_out(), horizontal_escape_triggers_600ms_post_escape_impulse_suppression() (+7 more)

### Community 135 - "wf_recast_shim.h"
Cohesion: 0.20
Nodes (9): WfBorderEdge, a, b, outward_xz, poly_ref, WfStraightPathStep, is_offmesh_link, link_user_id (+1 more)

### Community 136 - "NovaWorker"
Cohesion: 0.29
Nodes (3): NovaWorker, Option, Vec

### Community 137 - "WfBakeConfig"
Cohesion: 0.25
Nodes (8): WfBakeConfig, agent_height_m, agent_max_climb_m, agent_max_slope_deg, agent_radius_m, cell_height_m, cell_size_m, tile_size_m

### Community 138 - "wfs3_navmesh_bench.rs"
Cohesion: 0.30
Nodes (14): bench_indoor_navmesh_candidate(), bench_local_3d_baseline(), discover_wfs3_ids(), evaluate_candidate_paths(), extract_route_pairs(), load_wfs3(), print_stats_row(), RouterBenchStats (+6 more)

### Community 139 - "WfOffMeshLink"
Cohesion: 0.29
Nodes (7): WfOffMeshLink, area, bidirectional, end, radius, start, user_id

### Community 140 - "normalizeStateResponse"
Cohesion: 0.52
Nodes (7): normalizeStateResponse(), defaultFrameAbilityToggles(), defaultLocomotionPolicy(), defaultOverlaySnapshot(), defaultRouteSummary(), defaultWalkCounters(), defaultWorldCounts()

### Community 143 - "matrix_from_yaw_pitch"
Cohesion: 0.29
Nodes (8): matrix_from_yaw_pitch(), flat_bullet_jump_pre_align_cone_tightens_to_9_deg_and_6_deg_in_narrow_corridor(), pose_from_angles(), pre_align_gate_blocks_bullet_jump_until_camera_within_cone(), pre_aligning_keeps_wasd_and_shift_on_open_ground_and_releases_both_at_close_wall(), tas_arbiter_continuous_slew_and_cursor_mode_obey_75_rad_s2(), transference_gate_confirms_via_fast_pose_without_double_toggle(), active_void_sling_locks_vertical_aim_against_next_tick_jitter()

### Community 144 - "wf_bake_tile"
Cohesion: 0.67
Nodes (3): wf_bake_tile(), WfBakeConfig, WfOffMeshLink

### Community 148 - "IndoorNavMesh"
Cohesion: 0.11
Nodes (17): IndoorNavMesh, IndoorNavMeshInner, HashMap, LinkCostFn, Option, RwLock, Self, Vec (+9 more)

### Community 154 - "WfNavPoly"
Cohesion: 0.40
Nodes (5): WfNavPoly, area, poly_ref, vert_count, verts

## Knowledge Gaps
- **202 isolated node(s):** `MouseIn`, `KeyIn`, `WinRect`, `BitmapInfoHeader`, `LauncherInput` (+197 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `air_field.rs`, `movement_core_tests.rs`, `execute_ui_ocr`, `wfs3_navmesh_bench.rs`, `geometry_audit.rs`, `HudWaypointStabilizer`, `IndoorNavMesh`, `tas_combat.rs`, `planners/safety.rs`, `DynamicObstacle`, `capability_model_tests.rs`, `escape.rs`, `indoor_navmesh_router_tests.rs`, `triangulate.rs`, `generate_for_medium`, `TasWorldRef`, `landscape/mod.rs`, `navmesh_overlay.rs`, `generate_parkour_links`, `movement_diagnosis.rs`, `replay_3d.rs`, `TasAction`, `navmesh_worker.rs`, `tas_abilities_tests.rs`?**
  _High betweenness centrality (0.125) - this node is a cross-community bridge._
- **Why does `DecisionFrame` connect `replay.rs` to `String`, `TasMpcPlan`, `dev_proto.rs`, `replay_inspector.rs`, `live.rs`, `geometry_audit.rs`, `WorkerId`, `SceneDump`, `replay_3d.rs`, `AsyncReplayWriter`, `engine.rs`, `navmesh_overlay.rs`, `InputLeaseOwner`, `DynamicObstacle`, `root_cause.rs`, `TasPlanner`?**
  _High betweenness centrality (0.052) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `DynamicObstacle` to `String`, `air_field.rs`, `level_render.rs`, `Geometry`, `execute_ui_ocr`, `geometry_audit.rs`, `replay.rs`, `SceneDump`, `replay_3d.rs`, `TasWorldRef`, `engine.rs`, `planners/safety.rs`, `TasPlanner`?**
  _High betweenness centrality (0.043) - this node is a cross-community bridge._
- **What connects `MouseIn`, `KeyIn`, `WinRect` to the rest of the system?**
  _202 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13800904977375567 - nodes in this community are weakly interconnected._
- **Should `air_field.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.0919661733615222 - nodes in this community are weakly interconnected._
- **Should `Warframe — смещения игровых сущностей (локальный read-only разбор)` be split into smaller, more focused modules?**
  _Cohesion score 0.13333333333333333 - nodes in this community are weakly interconnected._
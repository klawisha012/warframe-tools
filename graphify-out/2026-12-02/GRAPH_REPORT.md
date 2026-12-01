# Graph Report - warframe-tools  (2026-12-02)

## Corpus Check
- 84 files · ~184,516 words
- Verdict: corpus is large enough that graph structure adds value.

## Summary
- 2136 nodes · 6081 edges · 73 communities (66 shown, 7 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 172 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `f8e1a48b`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- level_render.rs
- air_field.rs
- Warframe — смещения игровых сущностей (локальный read-only разбор)
- dev_proto.rs
- dev_api.rs
- Geometry
- SCurveCameraArbiter
- KeySequencer
- ArcSlot<T>
- reader.rs
- WalkCounters
- replay.rs
- HudWaypointStabilizer
- wf_mem/src/hud_waypoint.rs
- layout_infer.py
- Названия классов сущностей Warframe
- Навигация и маршрут на миникарте
- replay_inspector.rs
- tas_abilities_tests.rs
- Rust overlay
- engine.rs
- audit_route_3d
- d3
- replay_3d.rs
- generate
- 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`)
- warframe-tas/src/main.rs
- landscape/mod.rs
- capability_model_tests.rs
- escape.rs
- RawIn
- world_shims.rs
- abilities.rs
- vitals.rs
- plan_mpc
- wf-dev/src/main.rs
- 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`)
- AsyncReplayWriter
- tas_combat.rs
- TasPlanner
- TasWorldRef
- tas_core_tests.rs
- plan_local_3d
- minigames_tests.rs
- FakeMem
- Архитектура Warframe Tools (`ARCHITECTURE.md`)
- 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)
- capability_reader.rs
- hud_waypoint_probe.py
- sig_scanner.py
- Issue tracker: GitHub
- eelog.rs
- triage-labels.md
- Глоссарий понятий и алгоритмов `warframe-tools`
- Process
- Domain Docs
- PhysicsModel
- RgbaFrame
- capture_client_roi
- director/mod.rs
- minigames.rs
- ui_vision.rs
- 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`)
- test_sig_scanner.py
- 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`)
- ExportTests
- cs2_export.py
- entity_dump.py
- ProcessDiscoveryTests

## God Nodes (most connected - your core abstractions)
1. `Geometry` - 78 edges
2. `d3()` - 46 edges
3. `TasPlanner` - 38 edges
4. `plan_mpc()` - 38 edges
5. `TasAction` - 36 edges
6. `DecisionFrame` - 36 edges
7. `SensedEntity` - 33 edges
8. `TasWorldRef` - 31 edges
9. `run_cmd()` - 30 edges
10. `draw_3d_viewport()` - 30 edges

## Surprising Connections (you probably didn't know these)
- `execute_run()` --calls--> `d3()`  [INFERRED]
  apps/warframe-tas/src/tas/dev_api.rs → crates/wf_spatial/src/lib.rs
- `build_trace_report()` --calls--> `d3()`  [INFERRED]
  apps/warframe-tas/src/tas/dev_api.rs → crates/wf_spatial/src/lib.rs
- `audit_route_3d()` --calls--> `seg_aabb_hit()`  [INFERRED]
  apps/warframe-tas/src/tas/dev_api.rs → crates/wf_autopilot/src/air_field.rs
- `build_world()` --calls--> `d3()`  [INFERRED]
  apps/warframe-tas/src/tas/dev_api.rs → crates/wf_spatial/src/lib.rs
- `build_objects()` --calls--> `d3()`  [INFERRED]
  apps/warframe-tas/src/tas/dev_api.rs → crates/wf_spatial/src/lib.rs

## Import Cycles
- None detected.

## Communities (73 total, 7 thin omitted)

### Community 0 - "level_render.rs"
Cohesion: 0.13
Nodes (38): analyze_path_clearance(), analyze_path_clearance_classifies_clip_tight_and_clear(), box_tris(), canon_edge_key(), cross(), dot(), FeatureEdge, filtered_picking_skips_hidden_layers_and_ceiling_cut_and_returns_exact_hit_point() (+30 more)

### Community 1 - "air_field.rs"
Cohesion: 0.15
Nodes (11): dot3(), dynamic_edge_penalty(), LandscapeGuidance, normalize3(), Option, seg_aabb_hit(), should_use_sky_field(), sky_ray_field_enforces_terrain_clearance_floor_over_rising_hill() (+3 more)

### Community 2 - "Warframe — смещения игровых сущностей (локальный read-only разбор)"
Cohesion: 0.13
Nodes (14): 1. Как найдена сущность (без pointer-scan по значению), 2. Подтверждённые смещения (объект TennoAvatar), 3. Щит и энергия — найдены и проверены, 4. Инвентарь, 5. Проверка «жив ли объект», 6. Адреса (image base 0x140000000), 7. Инструменты (`wf_tools/`), Warframe — смещения игровых сущностей (локальный read-only разбор) (+6 more)

### Community 3 - "dev_proto.rs"
Cohesion: 0.12
Nodes (41): execute_raycast(), run_elapsed(), BallisticProfileDto, CameraArbiterDto, CtrlRequest, default_layer(), DumpRequest, DumpResponse (+33 more)

### Community 4 - "dev_api.rs"
Cohesion: 0.12
Nodes (44): apply_ctrl(), apply_tune_patch(), build_objects(), build_route(), build_state(), build_trace_events(), build_trace_report(), build_trace_summary() (+36 more)

### Community 5 - "Geometry"
Cohesion: 0.07
Nodes (66): xform_shape_point(), actor_array(), actors(), add(), Capsule, capsule_sweep_catches_narrow_doorframe_corner_and_low_lintel_missed_by_center_ray(), cell(), classify_dynamic_box() (+58 more)

### Community 6 - "SCurveCameraArbiter"
Cohesion: 0.09
Nodes (18): dir_from_yaw_pitch(), DirectionalImpulse, normalize3_or_z(), pose_basis_from_matrix(), PreAlignDecision, PreAlignGate, PreAlignState, Default (+10 more)

### Community 7 - "KeySequencer"
Cohesion: 0.07
Nodes (39): ability_scan(), action_ground_dir_xz(), angular_error_to_dir(), ArbiterTelemetry, ArbiterTickInput, calm_move_dir(), camera_basis_from_matrix(), CameraBasis (+31 more)

### Community 8 - "ArcSlot<T>"
Cohesion: 0.23
Nodes (10): arc_slot_tracks_sequence_and_shares_arc_without_deep_clone(), ArcSlot, ArcSlot<T>, Arc, AtomicU64, Default, Option, RwLock (+2 more)

### Community 9 - "reader.rs"
Cohesion: 0.08
Nodes (73): all_types(), AvatarTracker, blocks_movement(), build_frame(), build_frame_with(), camera_axes(), Capture, capture_visual_static() (+65 more)

### Community 10 - "WalkCounters"
Cohesion: 0.25
Nodes (6): cleaned_3d_dtos_omit_obsolete_tile_navmesh_and_avoid_fields(), LoadoutPolicyDto, Default, Self, TuneParams, WalkCounters

### Community 11 - "replay.rs"
Cohesion: 0.07
Nodes (61): BufWriter, aggregate_batch(), analyze_frames(), analyze_frames_detects_stall_hotspot_excluding_kneel(), analyze_replay_dir(), append_only_writer_recovers_after_crash_truncation(), BatchReport, current_git_rev() (+53 more)

### Community 12 - "HudWaypointStabilizer"
Cohesion: 0.23
Nodes (7): HudWaypointConfig, HudWaypointStabilizer, is_reversed(), Default, Option, Self, StabilizedWaypoint

### Community 13 - "wf_mem/src/hud_waypoint.rs"
Cohesion: 0.09
Nodes (45): obj(), classify_waypoint_kind(), contains_ci(), dist_sq(), extract_hud_waypoint_from_objects(), extract_hud_waypoint_with_mem(), extraction_unlocked_beats_objective_and_locked_exit_ignored(), FakeMem (+37 more)

### Community 14 - "layout_infer.py"
Cohesion: 0.06
Nodes (35): analyse(), common_type(), _contradicts(), _f(), field_name(), infer(), infer_class(), layout() (+27 more)

### Community 15 - "Названия классов сущностей Warframe"
Cohesion: 0.50
Nodes (3): Источники, Названия классов сущностей Warframe, Формат и обновление

### Community 17 - "replay_inspector.rs"
Cohesion: 0.20
Nodes (18): action_color(), card_frame(), clearance_badge(), clearance_badge_applies_clip_tight_clear_thresholds(), draw_inspected_shape_card(), draw_inspector(), draw_key_pills(), draw_pill() (+10 more)

### Community 18 - "tas_abilities_tests.rs"
Cohesion: 0.42
Nodes (9): box_tris(), corridor_geom(), floor_quad(), nova_wormhole_selects_3d_los_portal_and_rejects_blocked_dest(), Vec, titania_casts_razorwing_and_recovers_from_gravity_desync(), titania_exits_flight_before_capture_interact(), volt_speed_and_gauss_rush_select_ability_on_clear_corridor() (+1 more)

### Community 20 - "engine.rs"
Cohesion: 0.06
Nodes (60): build_replay_records(), build_scene_dump(), capture_chase_with_suppress_side_combat_still_targets_capture_npc(), collect_combat_candidates(), current_or_last_replay_id(), default_director_cfg(), default_live_mpc_cfg(), directive_slot() (+52 more)

### Community 21 - "audit_route_3d"
Cohesion: 0.50
Nodes (4): audit_route_3d(), key_to_scancode(), pt_aabb_dist(), Option

### Community 22 - "d3"
Cohesion: 0.09
Nodes (23): profile_label(), find_wormhole_target(), Option, AirField, Self, Vec, segment_travel_time_s(), is_near_combat() (+15 more)

### Community 23 - "replay_3d.rs"
Cohesion: 0.05
Nodes (101): App, apply_theme(), inspected_key(), main(), ReplayApp, Context, Instant, Option (+93 more)

### Community 24 - "generate"
Cohesion: 0.83
Nodes (3): generate(), push_flight_cone(), Vec

### Community 25 - "1. Модель мира и геометрия (`wf_spatial`, `wf_mem`)"
Cohesion: 0.17
Nodes (12): 1. Модель мира и геометрия (`wf_spatial`, `wf_mem`), 3D Spatial Sector (`sec_X_Z`) — `[Используется]`, Dynamic Obstacle (Динамическое препятствие) — `[Используется]`, HeightField (Карта высот) — `[Используется]`, Interactive Barrier (Интерактивный барьер) — `[Используется]`, Respawn Pit (Яма респавна) — `[Используется]`, Sight Geometry (Геометрия видимости) — `[Используется]`, Static World Collision (Статическая коллизия мира, `Geometry`, `WFG2`) — `[Используется]` (+4 more)

### Community 26 - "warframe-tas/src/main.rs"
Cohesion: 0.38
Nodes (5): cli_arg_value(), main(), Option, String, spawn_hotkeys()

### Community 27 - "landscape/mod.rs"
Cohesion: 0.07
Nodes (35): AStarNode, build_synthetic_4km_landscape(), cave_transition_detector_flags_entrance_dismount_and_switches_to_subterranean_without_thrashing(), CaveTransitionDetector, detect_world_topology(), find_forward_cave_portal(), GroundTrack, has_terrain_heightfield() (+27 more)

### Community 28 - "capability_model_tests.rs"
Cohesion: 0.21
Nodes (6): bent_60_deg_corridor_geom(), box_tris(), floor_quad(), gauss_mach_rush_sustains_straight_and_cancels_before_60_deg_corner(), landscape_archwing_summon_blink_cooldown_and_15m_cave_auto_dismount(), Vec

### Community 29 - "escape.rs"
Cohesion: 0.09
Nodes (28): doorway_jamb_pin_and_respawn_pit_guard_select_safe_walkable_detour(), EscapeManeuverKind, EscapeSolution, EscapeSolver, landing_validation_rejects_floorless_and_pits_with_elevator_extraction_exemptions(), LandingReject, LandingTargetKind, measure_trajectory_clearance() (+20 more)

### Community 31 - "world_shims.rs"
Cohesion: 0.29
Nodes (7): blocks_view(), foreground_pid(), game_focused(), key_name(), pressed_key(), Option, String

### Community 34 - "abilities.rs"
Cohesion: 0.09
Nodes (9): AbilityBuildParams, DesyncCorrection, DesyncObserver, Default, Self, should_cancel_gauss_rush(), step_kdrive_turn(), wrap_pi() (+1 more)

### Community 37 - "vitals.rs"
Cohesion: 0.16
Nodes (24): build_full_fixture(), decode_enc_f32(), decode_enc_i32(), decode_enc_u16(), delegation_flags_and_wrong_vtable_skip_fields_safely(), deref_handle(), FakeMem, PlayerVitals (+16 more)

### Community 38 - "plan_mpc"
Cohesion: 0.10
Nodes (26): action_dir_xz(), action_dt(), action_matches_prev(), BeamNode, chasm_penalty(), gauss_needs_pre_turn_cancel(), interact_penalty(), mode_family() (+18 more)

### Community 39 - "wf-dev/src/main.rs"
Cohesion: 0.11
Nodes (58): abort_to_orbiter(), append_run_log(), apply_tune_kv(), best_logged_duration(), build_tune_set_patch(), check(), cli_rejects_removed_tiles_map_and_legacy_flags(), director_cli_flags_build_tune_set_patch_and_validate_bounds() (+50 more)

### Community 41 - "2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`)"
Cohesion: 0.29
Nodes (7): 2. Навигация и алгоритмы поиска пути (`wf_spatial`, `wf_autopilot`, `wf_mem`), AirField (Локальное 3D-поле следования по полилинии, `wf_autopilot::air_field`) — `[Используется]`, Hierarchical Pathfinding (HPA*), MacroCorridor & MacroCorridorLock, Corridor-First Optimizer, Any-Angle Path (Funnel), Three-Tier Planner, Multi-Stop TSP Route, Parkour/Off-Mesh Links — `[Удалено]`, HUD Waypoint Pipeline (`HudDoorwayWaypoint`, `wf_mem::hud_waypoint`) — `[Используется]`, Local 3D PhysX Router (`plan_local_3d`, `HudWaypointLocal3D`) — `[Используется]`, SkyRayField (Поле лучей открытого мира) — `[Используется]`, TerrainSkyRouter & CaveTransitionDetector (`wf_spatial::landscape`) — `[Используется]`

### Community 42 - "AsyncReplayWriter"
Cohesion: 0.05
Nodes (46): AtomicU32, Box, TraceSample, async_writer_roundtrip_streams_world_route_frames_and_flushes_meta(), AsyncReplayWriter, drop_without_explicit_shutdown_flushes_and_finalizes_active_run(), IncidentRecord, minimal_scene() (+38 more)

### Community 45 - "tas_combat.rs"
Cohesion: 0.18
Nodes (19): CombatAction, CombatCandidate, CombatDirective, CombatEvalInput, FireMode, grate_blocks_trajectory(), lead_aim_point(), LoadoutPolicy (+11 more)

### Community 46 - "TasPlanner"
Cohesion: 0.13
Nodes (19): RespawnPit, air_field_does_not_thrash_near_local_goal(), commitment_duration_s(), CommitmentState, ControlDirective, distant_moving_target_does_not_thrash_air_field_or_commitment(), door_leaf_ahead_suppresses_lintel_bullet_jump(), dynamics_signature() (+11 more)

### Community 49 - "TasWorldRef"
Cohesion: 0.19
Nodes (10): clear_los_range_m(), step_archwing_6dof(), norm3(), Default, Option, Self, Vec, StepResult (+2 more)

### Community 51 - "tas_core_tests.rs"
Cohesion: 0.19
Nodes (14): air_field_builds_under_1ms_in_typical_room(), air_field_upper_window_beats_floor_stairs(), box_tris(), flight3d_navigates_3d_room_collision_free(), floor_quad(), mpc_clears_popup_barrier_in_3d(), mpc_default_disables_melee_slam_and_universal_exits_operator(), mpc_escapes_corner_starting_contact_without_aimglide_freeze() (+6 more)

### Community 52 - "plan_local_3d"
Cohesion: 0.11
Nodes (31): audit_corridor_clips(), has_floor_along_walk(), Local3DConfig, Local3DPath, NodeInfo, OpenItem, plan_local_3d(), point_in_aabb() (+23 more)

### Community 56 - "minigames_tests.rs"
Cohesion: 0.22
Nodes (14): extract_corpus_hex_masks_and_solve_across_16x9_and_21x9(), default_corpus_hex_centers(), rotate_hex_mask_cw(), solve_corpus_board(), corpus_ccw_shortcut_uses_single_right_click_when_5_cw_steps_needed(), generate_connected_corpus_board(), grineer_solver_never_fires_when_sweeping_across_toggled_pins(), hack_controller_policies_cipher_fallback_narmer_manual_and_exit_restore() (+6 more)

### Community 63 - "Архитектура Warframe Tools (`ARCHITECTURE.md`)"
Cohesion: 0.29
Nodes (6): 1. Карта подсистем (`[svc]` / `[mod]` / `[infra]`), 2. Масштабирование и целевые уровни охвата (Target = Tier 2), 3. Структура репозитория и маппинг модулей, 4. Выбор стека и архитектурные решения (ADR Index), Архитектура Warframe Tools (`ARCHITECTURE.md`), Правила границ зависимостей (Compile-Time Import Guard)

### Community 64 - "3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`)"
Cohesion: 0.18
Nodes (11): 3. Движение, физика и управление (`wf_autopilot`, `wf_spatial::physics`), Ballistic Arc Check (Баллистическая проверка дуги) — `[Используется]`, Camera Arbiter & S-Curve Steering (`TasArbiter`, `SCurveArbiter`) — `[Используется]`, Capability Model & Frame Abilities (`capabilities`, `abilities`) — `[Используется]`, Escape Maneuvers (`wf_autopilot::escape`) — `[Используется]`, Landing Slide (Подкат при приземлении) — `[Используется]`, Locomotion Medium & Medium Planners (`planners/{ground,air,operator,water_flight}`) — `[Используется]`, Maneuver Commitment (`CommitmentState`) — `[Используется]` (+3 more)

### Community 66 - "capability_reader.rs"
Cohesion: 0.06
Nodes (54): CapabilityModel, CapabilityQuery, LocomotionFamily, LocomotionPlan, ParkourStep, Default, Option, Self (+46 more)

### Community 71 - "hud_waypoint_probe.py"
Cohesion: 0.23
Nodes (14): classify_waypoint_kind(), _dist3(), extract_hud_waypoints(), is_valid_world_pos(), main(), Read-only probe for Warframe HUD doorway / objective / extraction waypoints.…, Read-only deref of MarkerInfo + 0x7D0 handle -> effect + 0x70 position., Inspect captured registry objects and extract validated HUD… (+6 more)

### Community 72 - "sig_scanner.py"
Cohesion: 0.21
Nodes (14): memoryview, _longest_anchor(), parse_pattern(), parse_pe_sections(), Read-only IDA-style PE byte-pattern & RIP-relative RVA resolver for…, Resolve `section_rva + match_offset + insn_len + disp32` for an x86-64 RIP-…, Extract `{section_name: (virtual_address, raw_bytes)}` from a PE32/PE32+ image., Scan PE `.text` (or a raw `.text` byte slice) for engine RVAs, falling back to… (+6 more)

### Community 74 - "Issue tracker: GitHub"
Cohesion: 0.29
Nodes (6): Conventions, Issue tracker: GitHub, Pull requests as a triage surface, Wayfinding operations, When a skill says "fetch the relevant ticket", When a skill says "publish to the issue tracker"

### Community 78 - "eelog.rs"
Cohesion: 0.13
Nodes (20): EeLogEvent, EeLogParser, EeLogState, finish_since(), latest_state(), MissionOutcome, parse_u32_after_ci(), parser_emits_control_ready_endless_rotations_and_bounty_stages() (+12 more)

### Community 80 - "Глоссарий понятий и алгоритмов `warframe-tools`"
Cohesion: 0.33
Nodes (5): 4. Бой, директор миссий и компьютерное зрение (`wf_autopilot`, `warframe-tas`), Combat System (`tas_combat`, `WeaponSlot`, `LoadoutPolicy`) — `[Используется]`, MissionDirector (`wf_autopilot::director`) — `[Используется]`, UI Vision & OCR Launcher (`apps/warframe-tas/src/ui_vision.rs`) — `[Используется]`, Глоссарий понятий и алгоритмов `warframe-tools`

### Community 82 - "Process"
Cohesion: 0.23
Nodes (5): main(), MEMORY_BASIC_INFORMATION64, MODULEENTRY32W, Process, Read-only process memory access for Warframe (no debugger, no writes). Handle…

### Community 86 - "Domain Docs"
Cohesion: 0.33
Nodes (5): Before exploring, read these, Domain Docs, File structure, Flag ADR conflicts, Use the glossary's vocabulary

### Community 89 - "PhysicsModel"
Cohesion: 0.27
Nodes (10): Body, bullet_jump_without_drag_follows_analytic_parabola(), ctrl_shift_air_roll_uses_its_own_boost(), Floor, grounded_body(), jumps_and_air_roll_reset_on_landing(), PhysicsModel, Default (+2 more)

### Community 92 - "RgbaFrame"
Cohesion: 0.19
Nodes (20): analyze_modal_frame(), CorpusHexExtraction, detect_endless_vote_buttons(), detect_endless_vote_buttons_across_16x9_and_21x9_and_reject_uniform_frames(), EndlessVoteButtons, extract_corpus_hex_masks(), extract_narmer_observation(), find_warframe_window() (+12 more)

### Community 94 - "capture_client_roi"
Cohesion: 0.19
Nodes (9): BitmapGuard, capture_client_roi(), MemDcGuard, NormRect, Drop, Result, Self, SelectedObjGuard (+1 more)

### Community 97 - "director/mod.rs"
Cohesion: 0.08
Nodes (48): bounty_tier_slot_norm(), CarryItemKind, chase_atom(), DirectorConfig, DirectorDecision, DirectorObservation, hold_atom(), interact_atom() (+40 more)

### Community 99 - "minigames.rs"
Cohesion: 0.13
Nodes (27): extract_grineer_across_1080p_1440p_16x9_and_3440x1440_21x9(), extract_grineer_observation(), angular_diff_rad(), corpus_oob_mask(), CorpusClick, CorpusSolution, GrineerObservation, GrineerPin (+19 more)

### Community 105 - "ui_vision.rs"
Cohesion: 0.20
Nodes (14): BitmapInfoHeader, edit_distance(), find_ui_label(), gdi_capture_count(), normalize_ui_token(), ocr_scan_image_path(), OcrTextBox, poll_modal_vision_is_zero_cost_when_modal_is_none() (+6 more)

### Community 107 - "5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`)"
Cohesion: 0.29
Nodes (7): 5. Рантайм и архитектура исполнения (`warframe-tas`, `wf_mem`, `wf_proto`), ArcSlot (`runtime/arc_slot.rs`) — `[Используется]`, AsyncTileCache (`wf_mem::cache`, `runtime/tile_cache.rs`, `~/.warframe-tools/tiles`) — `[Удалено]`, Dev HTTP API (`tas/dev_api.rs`, `wf_proto`, `wf-dev`) — `[Используется]`, EE.log Parser (`runtime/eelog.rs`) — `[Используется]`, Focus Guard (`tas/engine.rs`) — `[Используется]`, Memory Reader & Signature Scanner (`wf_mem::reader`, `offsets.rs`, `tools/dumper`) — `[Используется]`

### Community 108 - "test_sig_scanner.py"
Cohesion: 0.31
Nodes (4): _build_synthetic_pe(), _pack_rip_disp32(), Build a minimal valid x64 PE buffer with a .text section for read-only…, SigScannerTests

### Community 109 - "6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`)"
Cohesion: 0.25
Nodes (8): 2D Map Renderer (`wf_replay::map_render`, `wf-replay::replay_2d`, `/map`, `WFS1`/`WFS2`/`.wfscene`) — `[Удалено]`, 6. Реплеи и диагностика (`wf_replay`, `wf-replay`, `wf-dev`), Attach Gap (Разрыв подключения) — `[Используется]`, Decision Frame (Кадр решения) — `[Используется]`, Gameplay Time (Игровое время) — `[Используется]`, Run Replay (`WFR1` / `WFS3`, `AsyncReplayWriter`) — `[Используется]`, Stall Hotspot (Очаг застревания) — `[Используется]`, `wf-replay` (3D-просмотрщик прогонов) — `[Используется]`

### Community 112 - "cs2_export.py"
Cohesion: 0.36
Nodes (6): classes_from_snapshot(), code(), export(), Export verified Warframe layout and observed classes in cs2-dumper-style…, modules: {module_namespace: {group: {name: value}}}; schema groups become…, rust_offsets_code()

### Community 115 - "entity_dump.py"
Cohesion: 0.33
Nodes (15): Exception, _active_rvas(), capture(), find_warframe_pid(), header(), main(), ProcessEntry32W, qword() (+7 more)

## Knowledge Gaps
- **80 isolated node(s):** `MouseIn`, `KeyIn`, `MouseData`, `KeyData`, `WinRect` (+75 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **7 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Geometry` connect `Geometry` to `level_render.rs`, `air_field.rs`, `tas_combat.rs`, `TasPlanner`, `TasWorldRef`, `tas_abilities_tests.rs`, `plan_local_3d`, `audit_route_3d`, `d3`, `replay_3d.rs`, `landscape/mod.rs`, `capability_model_tests.rs`, `escape.rs`?**
  _High betweenness centrality (0.101) - this node is a cross-community bridge._
- **Why does `d3()` connect `d3` to `air_field.rs`, `director/mod.rs`, `dev_proto.rs`, `dev_api.rs`, `plan_mpc`, `HudWaypointStabilizer`, `tas_combat.rs`, `TasPlanner`, `TasWorldRef`, `engine.rs`, `plan_local_3d`, `landscape/mod.rs`, `escape.rs`?**
  _High betweenness centrality (0.065) - this node is a cross-community bridge._
- **Why does `DynamicObstacle` connect `Geometry` to `level_render.rs`, `air_field.rs`, `AsyncReplayWriter`, `replay.rs`, `TasPlanner`, `TasWorldRef`, `engine.rs`, `audit_route_3d`, `d3`, `plan_local_3d`?**
  _High betweenness centrality (0.056) - this node is a cross-community bridge._
- **Are the 45 inferred relationships involving `d3()` (e.g. with `build_objects()` and `build_trace_report()`) actually correct?**
  _`d3()` has 45 INFERRED edges - model-reasoned connections that need verification._
- **Are the 19 inferred relationships involving `plan_mpc()` (e.g. with `.plan_step_dt_inner()` and `clear_los_range_m()`) actually correct?**
  _`plan_mpc()` has 19 INFERRED edges - model-reasoned connections that need verification._
- **What connects `MouseIn`, `KeyIn`, `MouseData` to the rest of the system?**
  _80 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `level_render.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13352685050798258 - nodes in this community are weakly interconnected._
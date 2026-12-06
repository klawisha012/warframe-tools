//! Multi-stage scenario & priority integration tests for Universal 8-Atom `MissionDirector` (#67).

use wf_autopilot::director::{
    bounty_tier_slot_norm, CarryItemKind, CursorMode, DirectorConfig, DirectorObservation,
    HackFaction, HackMode, MissionDirector, ModalAction, SensedEntity, TaskAtomKind,
    TypedMissionFlags, UiModalState, WorldBarrierWorker, WorldTopology, BOUNTY_CONFIRM_NORM,
    VOTE_BATTLE_NORM, VOTE_EXTRACT_NORM,
};
use wf_autopilot::{InteractGate, MovementProfile, TasPhysics, TasPlanner, TasWorldRef, AgentState};
use wf_spatial::telemetry::InteractiveBarrierKind;

fn ent(kind: &str, pos: [f32; 3], cats: &[&str]) -> SensedEntity {
    SensedEntity::with_tags(kind, pos, &[kind], cats)
}

#[test]
fn priority_order_all_8_atoms_and_lockdown_preempts_extract() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();
    let mut obs = DirectorObservation {
        extraction_unlocked: true,
        entities: vec![ent("ExitMarkerInfo", [120.0, 0.0, 0.0], &["exit_pad", "objectives"])],
        ..DirectorObservation::default()
    };

    // P7 Extract when nothing higher is active.
    let d7 = dir.evaluate(&obs, &cfg);
    assert_eq!(d7.directive.atom, TaskAtomKind::Extract);
    assert_eq!(d7.directive.goal_pos, Some([120.0, 0.0, 0.0]));
    assert_eq!(d7.cursor_mode, CursorMode::Relative3DCamera);

    // P6 ExploreBountyStage preempts P7 Extract during active landscape bounty stage.
    obs.topology = WorldTopology::Landscape;
    obs.bounty_stage = 2;
    obs.entities.push(ent("BountySearchArea", [90.0, 0.0, 0.0], &["bounty_search"]));
    let d6 = dir.evaluate(&obs, &cfg);
    assert_eq!(d6.directive.atom, TaskAtomKind::ExploreBountyStage);
    assert_eq!(d6.directive.goal_pos, Some([90.0, 0.0, 0.0]));

    // P5 HoldOrClearZone preempts P6 ExploreBountyStage.
    obs.entities.push(ent("MobileDefenseActive", [70.0, 0.0, 0.0], &["mobile_defense_active"]));
    let d5 = dir.evaluate(&obs, &cfg);
    assert_eq!(d5.directive.atom, TaskAtomKind::HoldOrClearZone);
    assert_eq!(d5.directive.goal_pos, Some([70.0, 0.0, 0.0]));

    // P4 ChaseKill (Demolisher) preempts P5 HoldOrClearZone.
    obs.entities.push(ent("Demolisher", [50.0, 0.0, 0.0], &["demolisher", "enemies"]));
    let d4 = dir.evaluate(&obs, &cfg);
    assert_eq!(d4.directive.atom, TaskAtomKind::ChaseKill);
    assert_eq!(d4.directive.goal_pos, Some([50.0, 0.0, 0.0]));

    // P3 InteractObjective (SpyVaultConsole) preempts P4 ChaseKill.
    obs.entities.push(ent("SpyVaultConsole", [35.0, 0.0, 0.0], &["spy_console", "objectives"]));
    let d3 = dir.evaluate(&obs, &cfg);
    assert_eq!(d3.directive.atom, TaskAtomKind::InteractObjective);
    assert_eq!(d3.directive.goal_pos, Some([35.0, 0.0, 0.0]));
    assert!(d3.directive.suppress_side_combat);

    // P2 CarryToSocket preempts P3 InteractObjective.
    obs.carrying = Some(CarryItemKind::DataMass);
    obs.entities.push(ent("MobileDefenseConsole", [25.0, 0.0, 0.0], &["carry_socket"]));
    let d2 = dir.evaluate(&obs, &cfg);
    assert_eq!(d2.directive.atom, TaskAtomKind::CarryToSocket);
    assert_eq!(d2.directive.goal_pos, Some([25.0, 0.0, 0.0]));

    // P1 EmergencyUnblock (Lockdown PanicButtonMarkerInfo) preempts P2..P7 (including Extract!).
    obs.entities.push(ent("PanicButtonMarkerInfo", [12.0, 0.0, 0.0], &["lockdown", "objectives"]));
    let d1 = dir.evaluate(&obs, &cfg);
    assert_eq!(d1.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d1.directive.goal_pos, Some([12.0, 0.0, 0.0]));
    assert_eq!(d1.interact_gate, InteractGate::ConsoleOrElevator);

    // P0 UiModalAndMinigame preempts P1..P7 and switches to AbsoluteUiCursor.
    obs.ui_modal = UiModalState::ConsoleHack {
        faction: HackFaction::Grineer,
        ciphers_blocked: false,
    };
    let d0 = dir.evaluate(&obs, &cfg);
    assert_eq!(d0.directive.atom, TaskAtomKind::UiModalAndMinigame);
    assert!(matches!(d0.cursor_mode, CursorMode::AbsoluteUiCursor { .. }));

    // Peel back to pure Lockdown vs Extract: Lockdown preempts Extract, then clears -> Extract!
    let mut lockdown_vs_extract = DirectorObservation {
        extraction_unlocked: true,
        entities: vec![
            ent("ExitMarkerInfo", [120.0, 0.0, 0.0], &["exit_pad"]),
            ent("SecurityHackMarkerInfo", [15.0, 0.0, 0.0], &["objectives"]),
        ],
        ..DirectorObservation::default()
    };
    let dl = dir.evaluate(&lockdown_vs_extract, &cfg);
    assert_eq!(dl.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(dl.directive.goal_pos, Some([15.0, 0.0, 0.0]));

    // Closed elevator & friendship door also trigger P1 EmergencyUnblock.
    lockdown_vs_extract.entities[1] = ent("ElevatorUpMarkerInfo", [18.0, 0.0, 0.0], &["elevator"]);
    assert_eq!(dir.evaluate(&lockdown_vs_extract, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);
    lockdown_vs_extract.entities[1] = ent("FriendshipDoorMarkerInfo", [20.0, 0.0, 0.0], &["friendship_door"]);
    assert_eq!(dir.evaluate(&lockdown_vs_extract, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);

    // Unblocked -> resumes P7 Extract!
    lockdown_vs_extract.entities.truncate(1);
    let dex = dir.evaluate(&lockdown_vs_extract, &cfg);
    assert_eq!(dex.directive.atom, TaskAtomKind::Extract);
    assert_eq!(dex.directive.goal_pos, Some([120.0, 0.0, 0.0]));
}

#[test]
fn mobile_defense_and_carryables_pick_up_datamass_before_console_and_defend() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();

    // 1. Empty-handed: DataMass on floor at 10 m, Mobile Defense console waiting at 85 m.
    // Must pick up DataMass FIRST (P2 CarryToSocket), not run empty-handed to console!
    let mut obs = DirectorObservation {
        carrying: None,
        entities: vec![
            ent("MobileDefenseConsole", [85.0, 0.0, 0.0], &["objectives"]),
            ent("DataMassPickup", [10.0, 0.0, 0.0], &["objectives"]),
        ],
        ..DirectorObservation::default()
    };
    let d_pickup = dir.evaluate(&obs, &cfg);
    assert_eq!(d_pickup.directive.atom, TaskAtomKind::CarryToSocket);
    assert_eq!(d_pickup.directive.goal_pos, Some([10.0, 0.0, 0.0]));
    assert_eq!(d_pickup.interact_gate, InteractGate::ConsoleOrElevator);

    // 2. Holding DataMass -> deliver to MobileDefenseConsole at [85, 0, 0].
    obs.carrying = Some(CarryItemKind::DataMass);
    obs.entities.retain(|e| e.kind != "DataMassPickup");
    let d_deliver = dir.evaluate(&obs, &cfg);
    assert_eq!(d_deliver.directive.atom, TaskAtomKind::CarryToSocket);
    assert_eq!(d_deliver.directive.goal_pos, Some([85.0, 0.0, 0.0]));

    // 3. DataMass inserted -> MobileDefenseActive timer starts -> P5 HoldOrClearZone!
    obs.carrying = None;
    obs.entities = vec![ent("MobileDefenseActive", [85.0, 0.0, 0.0], &["mobile_defense_active"])];
    let d_hold = dir.evaluate(&obs, &cfg);
    assert_eq!(d_hold.directive.atom, TaskAtomKind::HoldOrClearZone);
    assert_eq!(d_hold.directive.goal_pos, Some([85.0, 0.0, 0.0]));

    // 4. Verify all other carryable types (PowerCell, VoidKey, CoolantCanister, Amphora).
    for (item, pickup_kind, socket_kind) in [
        (CarryItemKind::PowerCell, "PowerCellPickup", "ExcavatorNeedsPower"),
        (CarryItemKind::VoidKey, "VoidKeyPickup", "DisruptionConduit"),
        (CarryItemKind::CoolantCanister, "CoolantCanisterPickup", "SabotageSocket"),
        (CarryItemKind::Amphora, "AmphoraPickup", "AlchemyCrucible"),
    ] {
        obs.carrying = None;
        obs.entities = vec![
            ent(socket_kind, [40.0, 0.0, 0.0], &["objectives"]),
            ent(pickup_kind, [8.0, 0.0, 0.0], &["carry_pickup"]),
        ];
        let p = dir.evaluate(&obs, &cfg);
        assert_eq!(p.directive.atom, TaskAtomKind::CarryToSocket, "pickup failed for {pickup_kind}");
        assert_eq!(p.directive.goal_pos, Some([8.0, 0.0, 0.0]));

        obs.carrying = Some(item);
        obs.entities.truncate(1);
        let s = dir.evaluate(&obs, &cfg);
        assert_eq!(s.directive.atom, TaskAtomKind::CarryToSocket, "socket failed for {socket_kind}");
        assert_eq!(s.directive.goal_pos, Some([40.0, 0.0, 0.0]));
    }
}

#[test]
fn capture_lifecycle_chase_kill_to_downed_interact_to_extract() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();

    // Phase 1: Live CaptureTarget fleeing -> P4 ChaseKill, combat_stop set.
    let mut obs = DirectorObservation {
        now_s: 1.0,
        entities: vec![
            ent("CaptureTargetObjectiveMarker", [45.0, 0.0, 0.0], &["objectives"]),
            ent("RifleLancerAvatar", [15.0, 0.0, 0.0], &["enemies"]),
        ],
        ..DirectorObservation::default()
    };
    let d1 = dir.evaluate(&obs, &cfg);
    assert_eq!(d1.directive.atom, TaskAtomKind::ChaseKill);
    assert_eq!(d1.directive.goal_pos, Some([45.0, 0.0, 0.0]));
    assert_eq!(d1.combat_stop, Some([45.0, 0.0, 0.0]));
    assert_eq!(d1.interact_gate, InteractGate::None);

    // Phase 2: Target downed -> P3 InteractObjective [X], suppress_side_combat = true!
    obs.now_s = 4.0;
    obs.entities[0] = ent("CaptureTargetObjectiveNoKillMarker", [48.0, 0.0, 0.0], &["objectives"]);
    let d2 = dir.evaluate(&obs, &cfg);
    assert_eq!(d2.directive.atom, TaskAtomKind::InteractObjective);
    assert_eq!(d2.directive.goal_pos, Some([48.0, 0.0, 0.0]));
    assert!(d2.directive.suppress_side_combat);
    assert_eq!(d2.interact_gate, InteractGate::CaptureTarget);
    assert_eq!(d2.interact_stop, Some([48.0, 0.0, 0.0]));
    assert!(d2.reset_local_stop_gates);

    // Phase 3: Captured -> extraction unlocked -> P7 Extract (ignores leftover hallway enemies!).
    obs.now_s = 8.0;
    obs.extraction_unlocked = true;
    obs.entities = vec![
        ent("ExitMarkerInfo", [160.0, 0.0, 0.0], &["exit_pad", "objectives"]),
        ent("RifleLancerAvatar", [15.0, 0.0, 0.0], &["enemies"]),
    ];
    let d3 = dir.evaluate(&obs, &cfg);
    assert_eq!(d3.directive.atom, TaskAtomKind::Extract);
    assert_eq!(d3.directive.goal_pos, Some([160.0, 0.0, 0.0]));
    assert_eq!(d3.interact_gate, InteractGate::None);
    assert_eq!(d3.interact_stop, None);
    assert!(d3.reset_local_stop_gates);
}

#[test]
fn mid_mission_lotus_capture_to_exterminate_and_lockdown_reset_stop_gates_preserving_session_pits() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();
    let mut planner = TasPlanner::new(MovementProfile::UniversalParkour, TasPhysics::default());
    let world_ref = TasWorldRef { geom: None, dynamics: &[], pits: &[] };
    let st = AgentState::new_grounded([0.0, 0.0, 0.0]);

    // Step 1: Downed Capture target establishes local interact_stop & stuck timer in planner.
    let mut obs = DirectorObservation {
        level_id: 42,
        now_s: 2.0,
        entities: vec![ent("CaptureTargetObjectiveNoKillMarker", [20.0, 0.0, 0.0], &["objectives"])],
        ..DirectorObservation::default()
    };
    let d_cap = dir.evaluate(&obs, &cfg);
    dir.apply_to_planner(&d_cap, &mut planner);
    assert_eq!(planner.mpc_cfg.interact_stop, Some([20.0, 0.0, 0.0]));
    for _ in 0..8 {
        let _ = planner.plan_step_dt(&st, [20.0, 0.0, 0.0], 0.05, &world_ref);
    }
    assert!(planner.commitment_remaining_s() >= 0.0);

    // Step 2: Lotus converts Capture -> Exterminate (`EnemyZoneMarkerInfo` appears even if old ExitMarkerInfo lingered).
    obs.now_s = 6.0;
    obs.entities = vec![
        ent("EnemyZoneMarkerInfo", [90.0, 0.0, 0.0], &["objectives"]),
        ent("EliteSpacemanAvatar", [32.0, 0.0, 0.0], &["enemies"]),
        ent("ExitMarkerInfo", [180.0, 0.0, 0.0], &["exit_pad"]),
    ];
    let d_ext = dir.evaluate(&obs, &cfg);
    assert_eq!(d_ext.directive.atom, TaskAtomKind::ChaseKill);
    assert_eq!(d_ext.directive.goal_pos, Some([32.0, 0.0, 0.0]));
    assert!(dir.switched_from_capture());
    assert!(d_ext.reset_local_stop_gates, "mid-mission Lotus switch must reset local stop gates");
    assert!(d_ext.preserve_session_pits, "mid-mission shift must preserve in-session RespawnPit memory");

    dir.apply_to_planner(&d_ext, &mut planner);
    assert_eq!(planner.mpc_cfg.interact_stop, None, "stale Capture interact_stop must be cleared");
    assert_eq!(planner.commitment_remaining_s(), 0.0, "stale commitment must be cleared on shift");

    // Step 3: Also verify the 11-second fallback Capture -> Exterminate detector when EnemyZoneMarkerInfo is absent:
    // holds during Lotus voice line (< 11 s after target disappears), then switches to Exterminate at >= 11 s.
    let mut dir2 = MissionDirector::new();
    let f1 = DirectorObservation {
        level_id: 99,
        now_s: 0.0,
        entities: vec![ent("CaptureTargetObjectiveMarker", [25.0, 0.0, 0.0], &["objectives"])],
        ..DirectorObservation::default()
    };
    assert_eq!(dir2.evaluate(&f1, &cfg).directive.atom, TaskAtomKind::ChaseKill);

    let mut f2 = DirectorObservation {
        level_id: 99,
        now_s: 1.0,
        entities: vec![ent("RifleLancerAvatar", [30.0, 0.0, 0.0], &["enemies"])],
        ..DirectorObservation::default()
    };
    let d_wait1 = dir2.evaluate(&f2, &cfg);
    assert_eq!(d_wait1.directive.atom, TaskAtomKind::HoldOrClearZone);
    assert!(!dir2.switched_from_capture());

    f2.now_s = 7.0;
    assert!(!dir2.switched_from_capture());
    let _ = dir2.evaluate(&f2, &cfg);

    f2.now_s = 12.5;
    let d_fb = dir2.evaluate(&f2, &cfg);
    assert_eq!(d_fb.directive.atom, TaskAtomKind::ChaseKill);
    assert_eq!(d_fb.directive.goal_pos, Some([30.0, 0.0, 0.0]));
    assert!(dir2.switched_from_capture());
    assert!(d_fb.reset_local_stop_gates);
    assert!(d_fb.preserve_session_pits);
}

#[test]
fn endless_vote_modal_clicks_battle_until_target_rotations_then_extract() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig {
        target_rotations: 3,
        ..DirectorConfig::default()
    };

    // Active Defense wave -> P5 HoldOrClearZone on cryopod.
    let mut obs = DirectorObservation {
        completed_rotations: 0,
        entities: vec![ent("DefenseCryopod", [0.0, 0.0, 12.0], &["defense_pod", "objectives"])],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&obs, &cfg).directive.atom, TaskAtomKind::HoldOrClearZone);

    // Rotation 1 vote modal -> Battle (norm_x > 0.5).
    obs.completed_rotations = 1;
    obs.ui_modal = UiModalState::EndlessVote { completed_rotations: 1 };
    let r1 = dir.evaluate(&obs, &cfg);
    assert_eq!(r1.directive.atom, TaskAtomKind::UiModalAndMinigame);
    assert_eq!(
        r1.cursor_mode,
        CursorMode::AbsoluteUiCursor {
            norm_x: VOTE_BATTLE_NORM[0],
            norm_y: VOTE_BATTLE_NORM[1],
            click_left: true,
            click_right: false,
        }
    );
    if let CursorMode::AbsoluteUiCursor { norm_x, .. } = r1.cursor_mode {
        assert!(norm_x > 0.5);
    }
    assert!(matches!(r1.modal_action, ModalAction::VoteBattle { completed_rotations: 1, target_rotations: 3 }));

    // Rotation 2 vote modal -> Battle (norm_x > 0.5).
    obs.completed_rotations = 2;
    obs.ui_modal = UiModalState::EndlessVote { completed_rotations: 2 };
    let r2 = dir.evaluate(&obs, &cfg);
    if let CursorMode::AbsoluteUiCursor { norm_x, click_left, .. } = r2.cursor_mode {
        assert!(norm_x > 0.5 && click_left);
    } else {
        panic!("expected AbsoluteUiCursor on rotation 2 vote");
    }

    // Rotation 3 vote modal -> Extract (norm_x < 0.5)!
    obs.completed_rotations = 3;
    obs.ui_modal = UiModalState::EndlessVote { completed_rotations: 3 };
    let r3 = dir.evaluate(&obs, &cfg);
    assert_eq!(
        r3.cursor_mode,
        CursorMode::AbsoluteUiCursor {
            norm_x: VOTE_EXTRACT_NORM[0],
            norm_y: VOTE_EXTRACT_NORM[1],
            click_left: true,
            click_right: false,
        }
    );
    if let CursorMode::AbsoluteUiCursor { norm_x, .. } = r3.cursor_mode {
        assert!(norm_x < 0.5);
    }
    assert!(matches!(r3.modal_action, ModalAction::VoteExtract { completed_rotations: 3, target_rotations: 3 }));
}

#[test]
fn walkout_endless_survival_and_excavation_life_support_and_auto_extract_at_target_rotations() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig {
        target_rotations: 3,
        ..DirectorConfig::default()
    };

    // Survival rotation 1, oxygen healthy (72%) -> P5 HoldOrClearZone.
    let mut survival = DirectorObservation {
        completed_rotations: 1,
        life_support_pct: Some(72.0),
        extraction_unlocked: true,
        entities: vec![
            ent("SurvivalZone", [10.0, 0.0, 0.0], &["survival_zone"]),
            ent("LifeSupportCapsule", [24.0, 0.0, 5.0], &["life_support"]),
            ent("ExitMarkerInfo", [140.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let s1 = dir.evaluate(&survival, &cfg);
    assert_eq!(s1.directive.atom, TaskAtomKind::HoldOrClearZone);
    assert_eq!(s1.directive.goal_pos, Some([10.0, 0.0, 0.0]));

    // Oxygen drops below 45% (38%) -> P3 InteractObjective activates Life Support capsule!
    survival.life_support_pct = Some(38.0);
    let s_ls = dir.evaluate(&survival, &cfg);
    assert_eq!(s_ls.directive.atom, TaskAtomKind::InteractObjective);
    assert_eq!(s_ls.directive.goal_pos, Some([24.0, 0.0, 5.0]));
    assert!(s_ls.directive.suppress_side_combat);

    // Oxygen restored (80%) & completed_rotations reaches 3 -> switches automatically from P5 to P7 Extract!
    survival.life_support_pct = Some(80.0);
    survival.completed_rotations = 3;
    let s_ext = dir.evaluate(&survival, &cfg);
    assert_eq!(s_ext.directive.atom, TaskAtomKind::Extract);
    assert_eq!(s_ext.directive.goal_pos, Some([140.0, 0.0, 0.0]));

    // Excavation with leftover PowerCell in hand when completed_rotations == 3 -> goes straight to Extract!
    let excavation_done = DirectorObservation {
        completed_rotations: 3,
        carrying: Some(CarryItemKind::PowerCell),
        extraction_unlocked: true,
        entities: vec![
            ent("ExcavatorNeedsPower", [30.0, 0.0, 0.0], &["excavator_needs_power"]),
            ent("ExcavationDrill", [30.0, 0.0, 0.0], &["excavation_drill"]),
            ent("ExitMarkerInfo", [150.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let ex_done = dir.evaluate(&excavation_done, &cfg);
    assert_eq!(ex_done.directive.atom, TaskAtomKind::Extract);
    assert_eq!(ex_done.directive.goal_pos, Some([150.0, 0.0, 0.0]));
}

#[test]
fn console_hack_modes_auto_cipher_fallback_cipher_only_and_manual() {
    let mut dir = MissionDirector::new();
    let mut obs = DirectorObservation {
        ui_modal: UiModalState::ConsoleHack {
            faction: HackFaction::Corpus,
            ciphers_blocked: false,
        },
        cipher_charges_available: true,
        ..DirectorObservation::default()
    };

    // 1. AutoCipherWithFallback uses [Y] when cipher available & allowed.
    let mut cfg = DirectorConfig { hack_mode: HackMode::AutoCipherWithFallback, ..DirectorConfig::default() };
    let d_auto = dir.evaluate(&obs, &cfg);
    assert_eq!(d_auto.directive.atom, TaskAtomKind::UiModalAndMinigame);
    assert!(matches!(d_auto.cursor_mode, CursorMode::AbsoluteUiCursor { .. }));
    assert_eq!(d_auto.modal_action, ModalAction::PressCipherHotkey { faction: HackFaction::Corpus });

    // 2. AutoCipherWithFallback falls back to ManualHackSolve in Sortie/Nightmare (`ciphers_blocked = true`).
    obs.ui_modal = UiModalState::ConsoleHack {
        faction: HackFaction::Narmer,
        ciphers_blocked: true,
    };
    let d_fb = dir.evaluate(&obs, &cfg);
    assert_eq!(d_fb.modal_action, ModalAction::ManualHackSolve { faction: HackFaction::Narmer });

    // 3. CipherOnly reports CipherBlocked rather than invoking manual solver when blocked.
    cfg.hack_mode = HackMode::CipherOnly;
    let d_co = dir.evaluate(&obs, &cfg);
    assert_eq!(d_co.modal_action, ModalAction::CipherBlocked { faction: HackFaction::Narmer });

    // 4. ManualSolverOnly always invokes manual solver even when ciphers are available.
    obs.ui_modal = UiModalState::ConsoleHack {
        faction: HackFaction::Grineer,
        ciphers_blocked: false,
    };
    cfg.hack_mode = HackMode::ManualSolverOnly;
    let d_man = dir.evaluate(&obs, &cfg);
    assert_eq!(d_man.modal_action, ModalAction::ManualHackSolve { faction: HackFaction::Grineer });
}

#[test]
fn open_world_hub_npc_bounty_board_gate_5_stages_and_field_or_hub_requeue() {
    let mut dir = MissionDirector::new();
    let mut cfg = DirectorConfig {
        bounty_tier: 4,
        auto_accept_hub_bounty: true,
        bounty_repeat: true,
        ..DirectorConfig::default()
    };

    // 1. In Cetus Hub -> walk to Konzu (`HubBountyNpc` / `ConversationAction`).
    let mut obs = DirectorObservation {
        in_hub: true,
        topology: WorldTopology::Indoor,
        entities: vec![
            ent("HubBountyNpc", [18.0, 0.0, 6.0], &["hub_bounty_npc"]),
            ent("CetusGate", [95.0, 0.0, 0.0], &["hub_gate"]),
        ],
        ..DirectorObservation::default()
    };
    let s1 = dir.evaluate(&obs, &cfg);
    assert_eq!(s1.directive.atom, TaskAtomKind::ExploreBountyStage);
    assert_eq!(s1.directive.goal_pos, Some([18.0, 0.0, 6.0]));

    // 2. Bounty Board opens -> Tick 1 clicks tier 4 slot, Tick 2 clicks confirm acceptance!
    obs.ui_modal = UiModalState::HubBountyBoard { bounty_tier: 4 };
    let b1 = dir.evaluate(&obs, &cfg);
    assert_eq!(b1.directive.atom, TaskAtomKind::UiModalAndMinigame);
    let slot4 = bounty_tier_slot_norm(4);
    assert_eq!(
        b1.cursor_mode,
        CursorMode::AbsoluteUiCursor {
            norm_x: slot4[0],
            norm_y: slot4[1],
            click_left: true,
            click_right: false,
        }
    );
    assert_eq!(b1.modal_action, ModalAction::SelectBountyTier { tier: 4 });

    let b2 = dir.evaluate(&obs, &cfg);
    assert_eq!(
        b2.cursor_mode,
        CursorMode::AbsoluteUiCursor {
            norm_x: BOUNTY_CONFIRM_NORM[0],
            norm_y: BOUNTY_CONFIRM_NORM[1],
            click_left: true,
            click_right: false,
        }
    );
    assert_eq!(b2.modal_action, ModalAction::ConfirmBounty { tier: 4 });
    assert!(dir.bounty_queued());

    // 3. Board closes -> transitions to Hub Gate (`CetusGate` airlock)!
    obs.ui_modal = UiModalState::None;
    let s_gate = dir.evaluate(&obs, &cfg);
    assert_eq!(s_gate.directive.atom, TaskAtomKind::ExploreBountyStage);
    assert_eq!(s_gate.directive.goal_pos, Some([95.0, 0.0, 0.0]));

    // 4. Enter Plains of Eidolon (`Landscape`) -> run 5-stage Bounty!
    obs.in_hub = false;
    obs.topology = WorldTopology::Landscape;
    obs.bounty_stages_total = 5;

    // Stage 1: Cache sweep
    obs.bounty_stage = 1;
    obs.entities = vec![ent("SupplyCacheMarker", [210.0, 12.0, -40.0], &["bounty_search"])];
    assert_eq!(dir.evaluate(&obs, &cfg).directive.atom, TaskAtomKind::ExploreBountyStage);

    // Stage 2: Area Defense
    obs.bounty_stage = 2;
    obs.entities = vec![ent("BountyDefendZone", [320.0, 8.0, 50.0], &["bounty_hold_zone"])];
    assert_eq!(dir.evaluate(&obs, &cfg).directive.atom, TaskAtomKind::HoldOrClearZone);

    // Stage 3: Prisoner collar hack
    obs.bounty_stage = 3;
    obs.entities = vec![ent("RescuePrisonConsole", [410.0, 5.0, 90.0], &["rescue_console"])];
    assert_eq!(dir.evaluate(&obs, &cfg).directive.atom, TaskAtomKind::InteractObjective);

    // Stage 4: Drone escort / stage search
    obs.bounty_stage = 4;
    obs.entities = vec![ent("DroneEscortMarker", [500.0, 10.0, 110.0], &["bounty_stage"])];
    assert_eq!(dir.evaluate(&obs, &cfg).directive.atom, TaskAtomKind::ExploreBountyStage);

    // Stage 5: Assassinate Commander
    obs.bounty_stage = 5;
    obs.entities = vec![ent("AssassinationBossMarker", [620.0, 15.0, 140.0], &["boss"])];
    assert_eq!(dir.evaluate(&obs, &cfg).directive.atom, TaskAtomKind::ChaseKill);

    // 5a. Stage 5 completes with `bounty_repeat = true` -> walks to Field Bounty NPC tent!
    obs.bounty_stage = 0;
    obs.bounty_completed = true;
    obs.entities = vec![
        ent("FieldBountyNpc", [580.0, 14.0, 120.0], &["field_bounty_npc"]),
        ent("CetusGate", [0.0, 0.0, 0.0], &["hub_gate"]),
    ];
    let re_field = dir.evaluate(&obs, &cfg);
    assert_eq!(re_field.directive.atom, TaskAtomKind::ExploreBountyStage);
    assert_eq!(re_field.directive.goal_pos, Some([580.0, 14.0, 120.0]));

    // 5b. If no Field Bounty NPC is nearby, falls back to Hub Gate to re-queue inside Hub!
    obs.entities.remove(0);
    let re_hub = dir.evaluate(&obs, &cfg);
    assert_eq!(re_hub.directive.atom, TaskAtomKind::ExploreBountyStage);
    assert_eq!(re_hub.directive.goal_pos, Some([0.0, 0.0, 0.0]));

    // 5c. With `bounty_repeat = false` -> extracts via Hub Gate (`P7 Extract`)!
    cfg.bounty_repeat = false;
    let ex_hub = dir.evaluate(&obs, &cfg);
    assert_eq!(ex_hub.directive.atom, TaskAtomKind::Extract);
    assert_eq!(ex_hub.directive.goal_pos, Some([0.0, 0.0, 0.0]));
}

#[test]
fn star_chart_mission_matrix_rescue_spy_sabotage_interception_disruption_void_cascade() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig { target_rotations: 2, ..DirectorConfig::default() };

    // Sabotage: reactor console (P3) -> exposed reactor core (P4) -> Extract (P7).
    let mut sab = DirectorObservation {
        entities: vec![ent("SabotageConsole", [30.0, 0.0, 0.0], &["interact_objective"])],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&sab, &cfg).directive.atom, TaskAtomKind::InteractObjective);
    sab.entities = vec![ent("ReactorCoreTarget", [32.0, 2.0, 0.0], &["destroy_objective"])];
    assert_eq!(dir.evaluate(&sab, &cfg).directive.atom, TaskAtomKind::ChaseKill);

    // Interception: prioritizes uncaptured tower over already-held friendly tower.
    let inter = DirectorObservation {
        completed_rotations: 1,
        entities: vec![
            ent("InterceptionTower", [10.0, 0.0, 0.0], &["interception_tower"]),
            ent("UncapturedTowerMarker", [45.0, 0.0, 0.0], &["interception_tower"]),
        ],
        ..DirectorObservation::default()
    };
    let d_int = dir.evaluate(&inter, &cfg);
    assert_eq!(d_int.directive.atom, TaskAtomKind::HoldOrClearZone);
    assert_eq!(d_int.directive.goal_pos, Some([45.0, 0.0, 0.0]));

    // Void Cascade: Exolizer purge (P3) -> Exolizer zone hold (P5) -> Extract at rotation 2 (P7).
    let mut cascade = DirectorObservation {
        completed_rotations: 1,
        entities: vec![
            ent("ExolizerPurgeMarker", [22.0, 0.0, 0.0], &["interact_objective"]),
            ent("ExolizerZone", [22.0, 0.0, 0.0], &["endless_hold_zone"]),
            ent("ExitMarkerInfo", [110.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&cascade, &cfg).directive.atom, TaskAtomKind::InteractObjective);
    cascade.entities.remove(0);
    assert_eq!(dir.evaluate(&cascade, &cfg).directive.atom, TaskAtomKind::HoldOrClearZone);
    cascade.completed_rotations = 2;
    assert_eq!(dir.evaluate(&cascade, &cfg).directive.atom, TaskAtomKind::Extract);
}

#[test]
fn passive_exit_pad_never_preempts_capture_target() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();

    // Even if `extraction_unlocked` is spuriously true while a live CaptureTarget exists,
    // MissionDirector must pursue and capture the target first before latching Extract.
    let mut obs = DirectorObservation {
        level_id: 99,
        extraction_unlocked: true,
        entities: vec![
            ent("CaptureTargetObjectiveMarker", [40.0, 0.0, 0.0], &["objectives"]),
            ent("ExitMarkerInfo", [200.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let d1 = dir.evaluate(&obs, &cfg);
    assert_eq!(d1.directive.atom, TaskAtomKind::ChaseKill);
    assert_eq!(d1.directive.goal_pos, Some([40.0, 0.0, 0.0]));

    // Downed capture target -> InteractObjective [X], still not Extract.
    obs.entities[0] = ent("CaptureTargetObjectiveNoKillMarker", [45.0, 0.0, 0.0], &["objectives"]);
    let d2 = dir.evaluate(&obs, &cfg);
    assert_eq!(d2.directive.atom, TaskAtomKind::InteractObjective);
    assert_eq!(d2.directive.goal_pos, Some([45.0, 0.0, 0.0]));

    // Target captured and removed -> now Extract activates cleanly.
    obs.entities.remove(0);
    obs.entities[0] = ent("ExitMarkerInfo", [200.0, 0.0, 0.0], &["exit_pad", "objectives"]);
    let d3 = dir.evaluate(&obs, &cfg);
    assert_eq!(d3.directive.atom, TaskAtomKind::Extract);
    assert_eq!(d3.directive.goal_pos, Some([200.0, 0.0, 0.0]));
}

#[test]
fn nearby_elevator_door_control_console_triggers_interact_with_cooldown() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();

    // Distant elevator ContextAction (`door_control` from wf_mem::reader) at 45 m must NOT hijack Extract.
    let far_obs = DirectorObservation {
        level_id: 101,
        now_s: 10.0,
        player_pos: [0.0, 0.0, 0.0],
        extraction_unlocked: true,
        entities: vec![
            ent("OrokinElevatorButton", [45.0, 0.0, 0.0], &["door_control"]),
            ent("ExitMarkerInfo", [180.0, 15.0, 0.0], &["exit_pad", "objectives"]),
        ],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&far_obs, &cfg).directive.atom, TaskAtomKind::Extract);

    // Nearby elevator button (6 m away, same floor) MUST trigger P1 EmergencyUnblock + ConsoleOrElevator.
    let mut near_obs = far_obs.clone();
    near_obs.now_s = 12.0;
    near_obs.entities[0] = ent("OrokinElevatorButton", [6.0, 0.0, 0.0], &["door_control"]);
    let d_near = dir.evaluate(&near_obs, &cfg);
    assert_eq!(d_near.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d_near.directive.goal_pos, Some([6.0, 0.0, 0.0]));
    assert_eq!(d_near.interact_gate, InteractGate::ConsoleOrElevator);

    // Arriving at the console (`<= 2.4 m`) latches interact; after a short hold (>1.2s) cooldown
    // releases back to Extract so the bot rides the elevator instead of looping on the button.
    near_obs.player_pos = [5.2, 0.0, 0.0];
    near_obs.now_s = 13.0;
    let d_press = dir.evaluate(&near_obs, &cfg);
    assert_eq!(d_press.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d_press.interact_gate, InteractGate::ConsoleOrElevator);

    near_obs.now_s = 14.8;
    let d_cool = dir.evaluate(&near_obs, &cfg);
    assert_eq!(d_cool.directive.atom, TaskAtomKind::Extract);

    // Generic side-room `door_control` panel 7 m away on the SAME floor as Exit must NOT hijack Extract.
    let same_floor_panel = DirectorObservation {
        level_id: 102,
        now_s: 20.0,
        player_pos: [0.0, 0.0, 0.0],
        extraction_unlocked: true,
        hud_waypoint: Some([40.0, 0.0, 0.0]),
        entities: vec![
            ent("ReplicatedHitSwitch", [7.0, 0.0, 0.0], &["door_control"]),
            ent("ExitMarkerInfo", [180.0, 0.5, 0.0], &["exit_pad", "objectives"]),
        ],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&same_floor_panel, &cfg).directive.atom, TaskAtomKind::Extract);

    // Orokin/Corpus/Grineer elevator `ReplicatedHitSwitch` (`door_control`) directly at the active
    // HUD Waypoint (`<= 5.5 m`) MUST trigger P1 EmergencyUnblock + ConsoleOrElevator.
    let mut elev_hud_wp = same_floor_panel.clone();
    elev_hud_wp.now_s = 21.0;
    elev_hud_wp.hud_waypoint = Some([8.5, 1.0, 0.0]);
    let d_elev = dir.evaluate(&elev_hud_wp, &cfg);
    assert_eq!(d_elev.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d_elev.interact_gate, InteractGate::ConsoleOrElevator);

    // Repro of live stall `tas_1796286029451` (235 s stuck outside closed Void elevator door):
    // HUD Waypoint sits inside the elevator shaft `(70.9, 3.7, 11.55)` while the outer call
    // `ReplicatedHitSwitch` (`door_control`) sits outside the closed door `(65.0, 2.1, 9.2)`
    // (`6.55 m` from `hud_waypoint`, `<= 1.5 m` from the player, directly ahead toward the shaft).
    let outer_elev_call = DirectorObservation {
        level_id: 103,
        now_s: 65.0,
        player_pos: [64.04, 2.10, 8.89],
        extraction_unlocked: true,
        hud_waypoint: Some([70.90, 3.70, 11.55]),
        entities: vec![
            ent("ReplicatedHitSwitch", [65.0, 2.10, 9.20], &["door_control"]),
            ent("ExitMarkerInfo", [200.0, -5.0, 11.55], &["exit_pad", "objectives"]),
        ],
        ..DirectorObservation::default()
    };
    let d_outer = dir.evaluate(&outer_elev_call, &cfg);
    assert_eq!(
        d_outer.directive.atom,
        TaskAtomKind::EmergencyUnblock,
        "outer elevator call switch 6.55 m from shaft hud_waypoint must trigger EmergencyUnblock"
    );
    assert_eq!(d_outer.interact_gate, InteractGate::ConsoleOrElevator);

    // Repro of live stall `tas_1796360198196` (159x flip-flop inside Orokin Void elevator):
    // Approaching from outside latches the inner button `(23.8, -11.5, -9.5)` because `hud_wp`
    // sits inside the cabin `(23.8, -10.3, -11.4)`. Stepping inside causes Warframe to advance
    // `hud_wp` to the upper floor `(23.8, +10.0, -11.4)`; WorldBarrierWorker MUST keep the inner
    // button latched until `[X]` is pressed and cooldown triggers!
    let mut inner_elev = DirectorObservation {
        level_id: 104,
        now_s: 40.0,
        player_pos: [24.9, -9.9, -16.3],
        extraction_unlocked: true,
        hud_waypoint: Some([23.8, -10.3, -11.4]),
        entities: vec![
            ent("ReplicatedHitSwitch", [23.8, -11.5, -9.5], &["door_control"]),
            ent("ExitMarkerInfo", [200.0, 10.0, -11.4], &["exit_pad", "objectives"]),
        ],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&inner_elev, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);
    // Player enters cabin and Warframe shifts hud_waypoint to upper floor (+10.0 m).
    inner_elev.now_s = 41.0;
    inner_elev.player_pos = [23.8, -11.4, -12.5];
    inner_elev.hud_waypoint = Some([23.8, 10.0, -11.4]);
    let d_in_cabin = dir.evaluate(&inner_elev, &cfg);
    assert_eq!(
        d_in_cabin.directive.atom,
        TaskAtomKind::EmergencyUnblock,
        "stepping inside elevator cabin must keep inner [X] button latched even after hud_wp jumps upstairs"
    );
    // Walk to button, hold [X] for >= 0.7 s -> enters vertical elevator ride (`ConsoleOrElevator`
    // during the initial 0.85 s retry window, then `HoldPosition` once moving) so Warframe stays
    // still inside the cabin without tapping Shift/WASD (which would trigger a Warframe roll).
    inner_elev.now_s = 41.5;
    inner_elev.player_pos = [23.8, -11.4, -10.0];
    assert_eq!(dir.evaluate(&inner_elev, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);
    inner_elev.now_s = 42.3;
    let d_ride = dir.evaluate(&inner_elev, &cfg);
    assert_eq!(d_ride.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d_ride.interact_gate, InteractGate::ConsoleOrElevator);
    // Elevator rises to upper floor (`y = +10.0`) -> switches to `HoldPosition`, then settles >= 0.4 s -> Extract.
    inner_elev.now_s = 44.0;
    inner_elev.player_pos = [23.8, 0.0, -10.0];
    let d_rising = dir.evaluate(&inner_elev, &cfg);
    assert_eq!(d_rising.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d_rising.interact_gate, InteractGate::HoldPosition);
    inner_elev.now_s = 46.0;
    inner_elev.player_pos = [23.8, 10.0, -10.0];
    assert_eq!(dir.evaluate(&inner_elev, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);
    inner_elev.now_s = 46.2;
    assert_eq!(dir.evaluate(&inner_elev, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);
    inner_elev.now_s = 46.7;
    assert_eq!(dir.evaluate(&inner_elev, &cfg).directive.atom, TaskAtomKind::Extract);
}

#[test]
fn blocking_orokin_pressure_plate_routes_walk_over_and_cools_down_while_ignoring_side_traps() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();

    // 1. Side/trap FloorSquareTriggerSpawner with NO paired DynamicNavmeshBridge -> ignored.
    let side_trap = DirectorObservation {
        level_id: 201,
        now_s: 10.0,
        player_pos: [0.0, 0.0, 0.0],
        extraction_unlocked: true,
        hud_waypoint: Some([40.0, 0.0, 0.0]),
        entities: vec![
            ent("FloorSquareTriggerSpawner", [4.0, 0.0, 0.0], &["floor_switch"]),
            ent("ExitMarkerInfo", [200.0, 0.0, 0.0], &["exit_pad", "objectives"]),
        ],
        ..DirectorObservation::default()
    };
    assert_eq!(dir.evaluate(&side_trap, &cfg).directive.atom, TaskAtomKind::Extract);

    // 2. Live repro (`tas_1796309730362`): FloorTriggerSpawner at `[81.2, -2.85, 98.45]` paired
    //    with forward DynamicNavmeshBridge at `[81.25, -3.15, 93.2]` toward extraction waypoint
    //    `[49.6, 4.1, 23.2]` -> routes walk-over (`InteractGate::None`) onto the plate.
    let before_gate = DirectorObservation {
        level_id: 202,
        now_s: 30.0,
        player_pos: [80.5, -2.7, 94.7],
        extraction_unlocked: true,
        hud_waypoint: Some([49.6, 4.1, 23.2]),
        entities: vec![
            ent("FloorTriggerSpawner", [81.2, -2.85, 98.45], &["floor_switch"]),
            ent("DynamicNavmeshBridge", [81.25, -3.15, 93.2], &["navmesh_bridge"]),
            ent("ExitMarkerInfo", [49.6, 4.1, 23.2], &["exit_pad", "objectives"]),
        ],
        ..DirectorObservation::default()
    };
    let d_plate = dir.evaluate(&before_gate, &cfg);
    assert_eq!(d_plate.directive.atom, TaskAtomKind::EmergencyUnblock);
    assert_eq!(d_plate.directive.goal_pos, Some([81.2, -2.85, 98.45]));
    assert_eq!(d_plate.interact_gate, InteractGate::None);
    assert_eq!(d_plate.interact_stop, Some([81.2, -2.85, 98.45]));

    // 2b. Flying 1.2 m overhead on a BulletJump must NOT put the untriggered plate on cooldown.
    let mut overhead = before_gate.clone();
    overhead.now_s = 30.5;
    overhead.player_pos = [81.2, -1.65, 98.45];
    assert_eq!(dir.evaluate(&overhead, &cfg).directive.atom, TaskAtomKind::EmergencyUnblock);

    // 3. Stepping onto the plate (`<= 1.15 m` XZ, `<= 0.65 m` Y) puts it on a 20 s cooldown and resumes Extract.
    let mut on_plate = before_gate.clone();
    on_plate.now_s = 31.0;
    on_plate.player_pos = [81.0, -2.85, 98.1];
    assert_eq!(dir.evaluate(&on_plate, &cfg).directive.atom, TaskAtomKind::Extract);

    let mut after_plate = before_gate.clone();
    after_plate.now_s = 32.0;
    assert_eq!(dir.evaluate(&after_plate, &cfg).directive.atom, TaskAtomKind::Extract);

    // 4. Once past the gate (`z = 88.0`), even with a fresh director (no cooldown), it must NOT
    //    pull the player backward to the already-passed plate.
    let mut fresh_dir = MissionDirector::new();
    let mut past_gate = before_gate.clone();
    past_gate.player_pos = [81.2, -2.85, 88.0];
    assert_eq!(fresh_dir.evaluate(&past_gate, &cfg).directive.atom, TaskAtomKind::Extract);
}

#[test]
fn typed_mission_flags_cover_exterminate_hold_zone_and_all_four_interactive_barriers() {
    let mut dir = MissionDirector::new();
    let cfg = DirectorConfig::default();

    // 1. ConsoleX barrier (lockdown console)
    let obs_console = DirectorObservation {
        level_id: 301,
        extraction_unlocked: true,
        entities: vec![
            ent("PanicButtonMarkerInfo", [10.0, 0.0, 0.0], &["lockdown"]),
            ent("ExitMarkerInfo", [120.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let d_console = dir.evaluate(&obs_console, &cfg);
    assert!(d_console.flags.suppress_side_combat);
    assert!(!d_console.flags.objective_exterminate);
    assert!(!d_console.flags.hold_zone_exempt_stuck);
    let b_console = d_console.flags.active_barrier.expect("ConsoleX barrier");
    assert_eq!(b_console.kind, InteractiveBarrierKind::ConsoleX);
    assert_eq!(b_console.pos, [10.0, 0.0, 0.0]);

    // 2. PressurePlate barrier
    let obs_plate = DirectorObservation {
        level_id: 302,
        player_pos: [0.0, 0.0, 0.0],
        extraction_unlocked: true,
        hud_waypoint: Some([50.0, 0.0, 0.0]),
        entities: vec![
            ent("FloorTriggerSpawner", [4.0, 0.0, 0.0], &["floor_switch"]),
            ent("DynamicNavmeshBridge", [9.0, 0.0, 0.0], &["navmesh_bridge"]),
            ent("ExitMarkerInfo", [50.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let d_plate = dir.evaluate(&obs_plate, &cfg);
    let b_plate = d_plate.flags.active_barrier.expect("PressurePlate barrier");
    assert_eq!(b_plate.kind, InteractiveBarrierKind::PressurePlate);
    assert_eq!(b_plate.pos, [4.0, 0.0, 0.0]);

    // 3. DestructibleGrate barrier (reported in TypedMissionFlags while Extract stays active)
    let obs_grate = DirectorObservation {
        level_id: 303,
        player_pos: [0.0, 0.0, 0.0],
        extraction_unlocked: true,
        entities: vec![
            ent("VentGrate", [3.5, 0.5, 0.0], &["destructible_grate"]),
            ent("ExitMarkerInfo", [90.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let d_grate = dir.evaluate(&obs_grate, &cfg);
    assert_eq!(d_grate.directive.atom, TaskAtomKind::Extract);
    let b_grate = d_grate.flags.active_barrier.expect("DestructibleGrate barrier");
    assert_eq!(b_grate.kind, InteractiveBarrierKind::DestructibleGrate);
    assert_eq!(b_grate.pos, [3.5, 0.5, 0.0]);

    // 4. ForceHazard barrier (updraft / wind tunnel)
    let obs_hazard = DirectorObservation {
        level_id: 304,
        player_pos: [0.0, 0.0, 0.0],
        extraction_unlocked: true,
        entities: vec![
            ent("VoidAirStream", [5.0, 1.0, 0.0], &["force_hazard"]),
            ent("ExitMarkerInfo", [90.0, 0.0, 0.0], &["exit_pad"]),
        ],
        ..DirectorObservation::default()
    };
    let d_hazard = dir.evaluate(&obs_hazard, &cfg);
    assert_eq!(d_hazard.directive.atom, TaskAtomKind::Extract);
    let b_hazard = d_hazard.flags.active_barrier.expect("ForceHazard barrier");
    assert_eq!(b_hazard.kind, InteractiveBarrierKind::ForceHazard);
    assert_eq!(b_hazard.pos, [5.0, 1.0, 0.0]);

    // 5. Exterminate sets `objective_exterminate = true`, while Capture Chase sets it `false`.
    let obs_ext = DirectorObservation {
        level_id: 305,
        entities: vec![
            ent("EnemyZoneMarkerInfo", [60.0, 0.0, 0.0], &["objectives"]),
            ent("RifleLancerAvatar", [18.0, 0.0, 0.0], &["enemies"]),
        ],
        ..DirectorObservation::default()
    };
    let d_ext = dir.evaluate(&obs_ext, &cfg);
    assert_eq!(
        d_ext.flags,
        TypedMissionFlags {
            suppress_side_combat: false,
            objective_exterminate: true,
            hold_zone_exempt_stuck: false,
            active_barrier: None,
        }
    );

    let obs_cap = DirectorObservation {
        level_id: 306,
        entities: vec![ent("CaptureTargetObjectiveMarker", [25.0, 0.0, 0.0], &["objectives"])],
        ..DirectorObservation::default()
    };
    let d_cap = dir.evaluate(&obs_cap, &cfg);
    assert!(d_cap.flags.suppress_side_combat);
    assert!(!d_cap.flags.objective_exterminate);

    // 6. HoldOrClearZone sets `hold_zone_exempt_stuck = true`.
    let obs_hold = DirectorObservation {
        level_id: 307,
        entities: vec![ent("DefenseCryopod", [5.0, 0.0, 0.0], &["defense_pod"])],
        ..DirectorObservation::default()
    };
    let d_hold = dir.evaluate(&obs_hold, &cfg);
    assert!(d_hold.flags.hold_zone_exempt_stuck);
    assert!(!d_hold.flags.objective_exterminate);
}

#[test]
fn world_barrier_worker_tracks_cooldowns_force_hazards_and_respawn_pits() {
    let mut worker = WorldBarrierWorker::new();

    // 1. Updraft ForceHazard within 12 m is reported; > 12 m is ignored.
    let mut obs = DirectorObservation {
        now_s: 1.0,
        player_pos: [0.0, 0.0, 0.0],
        entities: vec![ent("UpdraftVent", [8.0, 2.0, 0.0], &["updraft"])],
        ..DirectorObservation::default()
    };
    let ev = worker.evaluate(&obs);
    assert!(ev.blocking.is_none());
    assert_eq!(ev.active_barrier.map(|b| b.kind), Some(InteractiveBarrierKind::ForceHazard));

    obs.entities[0].pos = [25.0, 0.0, 0.0];
    assert!(worker.evaluate(&obs).active_barrier.is_none());

    // 2. RespawnPit detection: teleport >= 9 m backward & +2.5 m upward records deduplicated pit.
    let goal = [100.0, 0.0, 0.0];
    let fell_pos = [30.0, -8.0, 5.0];
    let respawned_pos = [20.0, 0.0, 5.0]; // moved back from goal (+10 m dist) and +8 m upward
    assert!(worker.track_respawn_pit(
        Some(fell_pos),
        respawned_pos,
        goal,
        None,
        false,
        false,
    ));
    assert_eq!(worker.session_pits().len(), 1);
    assert!(worker.session_pits()[0].contains(fell_pos));

    // Duplicate pit within 3.5 m XZ is deduplicated.
    assert!(worker.track_respawn_pit(
        Some([31.0, -7.5, 5.5]),
        respawned_pos,
        goal,
        None,
        false,
        false,
    ));
    assert_eq!(worker.session_pits().len(), 1);

    // Operator transference or normal upward jump toward goal must NOT record a pit.
    assert!(!worker.track_respawn_pit(
        Some(fell_pos),
        respawned_pos,
        goal,
        None,
        true,
        false,
    ));
    assert!(!worker.track_respawn_pit(
        Some([20.0, 0.0, 0.0]),
        [35.0, 4.0, 0.0],
        goal,
        None,
        false,
        false,
    ));

    // Resetting mission cooldowns preserves in-session RespawnPit memory; clear_session_pits clears it.
    worker.reset_cooldowns();
    assert_eq!(worker.session_pits().len(), 1);
    worker.clear_session_pits();
    assert!(worker.session_pits().is_empty());
}

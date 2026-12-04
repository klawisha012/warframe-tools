//! Entity & marker predicates across all Warframe mission types and world barriers.

use wf_spatial::d3;

use super::{CarryItemKind, DirectorObservation, SensedEntity};

pub fn is_exit_entity(e: &SensedEntity) -> bool {
    e.has_cat("exit_pad") || e.has_type("ExitMarkerInfo")
}

pub fn is_extraction_unlock_entity(e: &SensedEntity) -> bool {
    e.has_cat("extraction_unlocked")
        || e.has_type("NewExtractionMarker")
        || (e.has_cat("objectives") && is_exit_entity(e))
}

pub fn is_lockdown_console(e: &SensedEntity) -> bool {
    e.has_cat("lockdown")
        || e.has_cat("alarm_console")
        || e.has_type("PanicButtonMarkerInfo")
        || e.has_type("SecurityHackMarkerInfo")
}

pub fn is_elevator_panel(e: &SensedEntity) -> bool {
    e.has_cat("elevator")
        || e.has_type("ElevatorUpMarkerInfo")
        || e.has_type("ElevatorDownMarkerInfo")
        || e.contains_ci("ElevatorCall")
        || e.contains_ci("ElevatorSwitch")
}

/// Matches explicit Warframe elevator control panels (`ElevatorButton`/`ElevatorPanel`/`ElevatorControl`)
/// on the same floor, OR a `door_control` switch (`ReplicatedHitSwitch`) when the active HUD Waypoint
/// itself points directly into the elevator cabin (`<= 5.5 m` from the switch). Generic side-corridor
/// Void laser traps / alarm panels are never within `5.5 m` of the HUD Waypoint and never hijack routing.
pub fn is_nearby_console_control(world: &DirectorObservation, e: &SensedEntity) -> bool {
    let dxz = (world.player_pos[0] - e.pos[0]).hypot(world.player_pos[2] - e.pos[2]);
    let dy = (world.player_pos[1] - e.pos[1]).abs();
    if dy > 2.5 {
        return false;
    }
    let is_elevator_ctrl = e.contains_ci("ElevatorButton")
        || e.contains_ci("ElevatorPanel")
        || e.contains_ci("ElevatorControl");
    if is_elevator_ctrl {
        return dxz <= 10.0;
    }
    if e.has_cat("door_control") && dxz <= 14.0 {
        // Never let a nearby Void trap/door console steal `[X]` from a downed CaptureTarget.
        let near_downed_capture = world.entities.iter().any(|c| {
            is_capture_downed(c)
                && (world.player_pos[0] - c.pos[0]).hypot(world.player_pos[2] - c.pos[2]) <= 16.0
                && (world.player_pos[1] - c.pos[1]).abs() <= 3.5
        });
        if near_downed_capture {
            return false;
        }
        if let Some(wp) = world.hud_waypoint {
            // Real Warframe elevators always spawn a vertical pair of `door_control` switches at
            // the same `(x, z)` on lower & upper floors (`dxz <= 1.2 m`, `|dy| >= 4.0 m`), whereas
            // Orokin Void Defense laser traps are single-floor rings (`>= 2` other same-floor switches).
            let has_vertical_elevator_pair = world.entities.iter().any(|other| {
                other.has_cat("door_control")
                    && (other.pos[0] - e.pos[0]).hypot(other.pos[2] - e.pos[2]) <= 1.2
                    && (other.pos[1] - e.pos[1]).abs() >= 4.0
            });
            let same_floor_siblings = world
                .entities
                .iter()
                .filter(|other| {
                    other.has_cat("door_control")
                        && (other.pos[1] - e.pos[1]).abs() < 1.5
                        && {
                            let d = (other.pos[0] - e.pos[0]).hypot(other.pos[2] - e.pos[2]);
                            (2.0..=22.0).contains(&d)
                        }
                })
                .count();
            if !has_vertical_elevator_pair && same_floor_siblings >= 1 {
                return false;
            }
            if d3(wp, e.pos) <= 5.5 {
                return true;
            }
            let player_to_wp_xz = (world.player_pos[0] - wp[0]).hypot(world.player_pos[2] - wp[2]);
            let wp_dy = (wp[1] - world.player_pos[1]).abs();
            if has_vertical_elevator_pair {
                if d3(wp, e.pos) <= 12.5 && dxz <= 12.0 && player_to_wp_xz <= 16.0 && wp_dy <= 4.5 {
                    return true;
                }
            } else if d3(wp, e.pos) <= 7.0
                && dxz <= 3.5
                && player_to_wp_xz <= 10.5
                && (wp[1] - e.pos[1]).abs() >= 1.0
                && wp_dy <= 4.5
            {
                return true;
            }
        }
    }
    false
}

pub fn is_friendship_door(e: &SensedEntity) -> bool {
    e.has_cat("friendship_door")
        || e.has_type("FriendshipDoorMarkerInfo")
        || e.contains_ci("FriendshipDoor")
        || e.contains_ci("CoopDoor")
}

/// Matches a pass-through floor pressure plate (`FloorTriggerSpawner` / `FloorSquareTriggerSpawner`)
/// on the player's floor (`<= 12 m` XZ) that is paired with a `DynamicNavmeshBridge` (`<= 9.5 m`)
/// still ahead of the player toward `hud_waypoint`. Optional side-corridor trap plates without a
/// paired `DynamicNavmeshBridge` (or behind an already-passed gate) are ignored.
pub fn is_blocking_pressure_plate(world: &DirectorObservation, e: &SensedEntity) -> bool {
    let is_plate = e.has_cat("floor_switch")
        || e.has_type("FloorTriggerSpawner")
        || e.has_type("FloorSquareTriggerSpawner");
    if !is_plate {
        return false;
    }
    let dxz = (world.player_pos[0] - e.pos[0]).hypot(world.player_pos[2] - e.pos[2]);
    let dy = (world.player_pos[1] - e.pos[1]).abs();
    if dxz > 8.5 || dy > 2.5 {
        return false;
    }
    world.entities.iter().any(|b| {
        let is_bridge = b.has_cat("navmesh_bridge") || b.has_type("DynamicNavmeshBridge");
        if !is_bridge || d3(e.pos, b.pos) > 9.5 {
            return false;
        }
        match world.hud_waypoint {
            Some(wp) => {
                let d_bridge = d3(b.pos, wp);
                let d_player = d3(world.player_pos, wp);
                let d_plate = d3(e.pos, wp);
                d_bridge <= d_player + 1.0 && d_bridge <= d_plate + 2.0 && d_plate <= d_player + 4.5
            }
            None => true,
        }
    })
}

/// Matches a nearby breakable vent/fan/floor grate (`DestructibleGrate`) within `8.0 m` XZ.
pub fn is_destructible_grate(world: &DirectorObservation, e: &SensedEntity) -> bool {
    let is_grate = e.has_cat("destructible_grate")
        || e.has_cat("grate")
        || e.contains_ci("VentGrate")
        || e.contains_ci("DestructibleGrate")
        || e.contains_ci("FanGrate")
        || e.contains_ci("BreakableGrate")
        || e.contains_ci("GrateHatch");
    if !is_grate {
        return false;
    }
    let dxz = (world.player_pos[0] - e.pos[0]).hypot(world.player_pos[2] - e.pos[2]);
    let dy = (world.player_pos[1] - e.pos[1]).abs();
    dxz <= 8.0 && dy <= 3.5
}

/// Matches a nearby updraft, wind tunnel, laser barrier, or force field (`ForceHazard`) within `12.0 m`.
pub fn is_force_hazard(world: &DirectorObservation, e: &SensedEntity) -> bool {
    let is_hazard = e.has_cat("force_hazard")
        || e.has_cat("updraft")
        || e.contains_ci("Updraft")
        || e.contains_ci("WindTunnel")
        || e.contains_ci("ForceHazard")
        || e.contains_ci("ForceField")
        || e.contains_ci("LaserBarrier")
        || e.contains_ci("VoidAirStream");
    if !is_hazard {
        return false;
    }
    d3(world.player_pos, e.pos) <= 12.0
}

pub fn is_pickup_for_item(e: &SensedEntity, item: CarryItemKind) -> bool {
    match item {
        CarryItemKind::DataMass => {
            e.contains_ci("DataMass")
                && !e.contains_ci("Socket")
                && !e.contains_ci("Console")
        }
        CarryItemKind::PowerCell => {
            e.contains_ci("PowerCell") || e.contains_ci("EnergyCellPickup")
        }
        CarryItemKind::VoidKey => {
            e.contains_ci("VoidKey")
                || e.contains_ci("ConduitKey")
                || e.contains_ci("VitoplastPickup")
        }
        CarryItemKind::CoolantCanister => {
            e.contains_ci("CoolantCanister")
                || e.contains_ci("FuelCell")
                || e.contains_ci("CoolantCell")
        }
        CarryItemKind::Amphora => e.contains_ci("Amphora"),
    }
}

pub fn is_socket_for_item(e: &SensedEntity, item: Option<CarryItemKind>) -> bool {
    if e.has_cat("carry_socket") {
        return true;
    }
    match item {
        Some(CarryItemKind::DataMass) => {
            e.contains_ci("MobileDefenseConsole")
                || e.contains_ci("DeceptionCore")
                || e.contains_ci("DataMassSocket")
                || e.contains_ci("TerminalSocket")
        }
        Some(CarryItemKind::PowerCell) => {
            e.has_cat("excavator_needs_power")
                || e.contains_ci("ExcavatorNeedsPower")
                || e.contains_ci("PowerSocket")
        }
        Some(CarryItemKind::VoidKey) => {
            e.contains_ci("DisruptionConduit")
                || e.contains_ci("ArtifactConduit")
                || e.contains_ci("ConduitSocket")
                || e.contains_ci("VitoplastRupture")
        }
        Some(CarryItemKind::CoolantCanister) => {
            e.contains_ci("SabotageSocket")
                || e.contains_ci("CoolantSocket")
                || e.contains_ci("FuelPort")
                || e.contains_ci("ReactorPort")
        }
        Some(CarryItemKind::Amphora) => {
            e.contains_ci("AlchemyCrucible") || e.contains_ci("CrucibleSocket")
        }
        None => false,
    }
}

pub fn is_capture_downed(e: &SensedEntity) -> bool {
    e.has_cat("capture_downed")
        || e.has_type("CaptureTargetObjectiveNoKillMarker")
        || e.contains_ci("CaptureTargetDowned")
}

pub fn is_capture_live(e: &SensedEntity) -> bool {
    !is_capture_downed(e) && e.contains_ci("CaptureTarget")
}

pub fn is_life_support_capsule(e: &SensedEntity) -> bool {
    e.has_cat("life_support")
        || e.contains_ci("LifeSupportCapsule")
        || e.contains_ci("LifeSupportTower")
        || e.contains_ci("SurvivalLifeSupportMarker")
}

pub fn is_objective_console(e: &SensedEntity) -> bool {
    e.has_cat("rescue_console")
        || e.has_cat("spy_console")
        || e.has_cat("interact_objective")
        || e.contains_ci("RescuePrisonConsole")
        || e.contains_ci("PrisonDoorConsole")
        || e.contains_ci("RescueMarkerInfo")
        || e.contains_ci("SpyVaultConsole")
        || e.contains_ci("DataVaultConsole")
        || e.contains_ci("SpyMarkerInfo")
        || e.contains_ci("SabotageConsole")
        || e.contains_ci("ReactorConsole")
        || e.contains_ci("ExolizerPurge")
}

pub fn is_demolisher(e: &SensedEntity) -> bool {
    e.has_cat("demolisher") || e.contains_ci("Demolisher") || e.contains_ci("Demolyst")
}

pub fn is_boss_target(e: &SensedEntity) -> bool {
    e.has_cat("boss")
        || e.has_cat("assassination_target")
        || e.contains_ci("AssassinationBoss")
        || e.contains_ci("BossMarkerInfo")
        || e.contains_ci("AssassinateTarget")
}

pub fn is_destructible_objective(e: &SensedEntity) -> bool {
    e.has_cat("destroy_objective")
        || e.contains_ci("ReactorCoreTarget")
        || e.contains_ci("SabotageCoreTarget")
        || e.contains_ci("InfestedHive")
}

pub fn is_exterminate_zone_or_attack(e: &SensedEntity) -> bool {
    !is_capture_live(e)
        && !is_capture_downed(e)
        && (e.has_type("EnemyZoneMarkerInfo")
            || e.has_type("AttackMarkerInfo")
            || e.has_cat("kill_objective"))
}

pub fn is_live_enemy(e: &SensedEntity) -> bool {
    e.has_cat("enemies")
}

pub fn is_non_endless_hold_zone(e: &SensedEntity) -> bool {
    e.has_cat("mobile_defense_active")
        || e.has_cat("bounty_hold_zone")
        || e.contains_ci("MobileDefenseActive")
        || e.contains_ci("TerminalDefendMarker")
        || e.contains_ci("BountyDefendZone")
        || e.contains_ci("AreaControlMarker")
        || e.contains_ci("DefendReactorMarker")
}

pub fn is_uncaptured_interception_tower(e: &SensedEntity) -> bool {
    e.contains_ci("UncapturedTower") || e.contains_ci("EnemyTowerMarker")
}

pub fn is_endless_hold_zone(e: &SensedEntity) -> bool {
    e.has_cat("defense_pod")
        || e.has_cat("interception_tower")
        || e.has_cat("excavation_drill")
        || e.has_cat("survival_zone")
        || e.has_cat("endless_hold_zone")
        || e.contains_ci("DefenseCryopod")
        || e.contains_ci("CryopodMarkerInfo")
        || e.contains_ci("InterceptionTower")
        || e.contains_ci("TerritoryTower")
        || e.contains_ci("ExcavationDrill")
        || e.contains_ci("ExcavatorSite")
        || e.contains_ci("SurvivalZone")
        || e.contains_ci("ExolizerZone")
        || e.contains_ci("ActiveConduitZone")
        || e.contains_ci("VoidFloodZone")
}

pub fn is_bounty_npc(e: &SensedEntity) -> bool {
    e.has_cat("hub_bounty_npc")
        || e.has_cat("field_bounty_npc")
        || e.has_cat("bounty_npc")
        || e.contains_ci("BountyNpc")
        || e.contains_ci("ConversationAction")
        || e.contains_ci("Konzu")
        || e.contains_ci("Eudico")
        || e.contains_ci("MotherBounty")
}

pub fn is_hub_gate(e: &SensedEntity) -> bool {
    e.has_cat("hub_gate")
        || e.contains_ci("CetusGate")
        || e.contains_ci("FortunaElevatorGate")
        || e.contains_ci("NecraliskGate")
        || e.contains_ci("LandscapeGate")
        || e.contains_ci("HubGate")
}

pub fn is_bounty_explore_marker(e: &SensedEntity) -> bool {
    e.has_cat("bounty_search")
        || e.has_cat("bounty_stage")
        || e.contains_ci("BountySearchArea")
        || e.contains_ci("SupplyCacheMarker")
        || e.contains_ci("CacheRadiusMarker")
        || e.contains_ci("DroneEscortMarker")
        || e.contains_ci("BountyStageMarker")
}

//! Canonical cross-crate boundary contracts for Dual-Scale Lock-Free Autopilot (#59).

use serde::{Deserialize, Serialize};

/// Macro world topology governing indoor portal routing vs open-landscape 3D routing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldTopology {
    #[default]
    Indoor,
    Landscape,
}

/// High-frequency (500 Hz) lock-free player & camera pose snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FastPose {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub camera_matrix: [f32; 16],
    pub player_pos: [f32; 3],
    pub avatar_addr: u64,
    pub in_operator: bool,
    pub in_archwing: bool,
    pub in_vehicle: bool,
    pub hp: f32,
    pub shield: f32,
    pub energy: f32,
}

impl Default for FastPose {
    fn default() -> Self {
        Self {
            seq: 0,
            timestamp_ms: 0,
            camera_matrix: [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ],
            player_pos: [0.0; 3],
            avatar_addr: 0,
            in_operator: false,
            in_archwing: false,
            in_vehicle: false,
            hp: 100.0,
            shield: 100.0,
            energy: 150.0,
        }
    }
}

/// Detected equipped Warframe (`PowerSuit`) class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FrameKind {
    #[default]
    Generic,
    Titania,
    Wukong,
    Volt,
    Gauss,
    Nova,
    Zephyr,
}

/// Active non-Warframe vehicle or transference avatar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehicleKind {
    #[default]
    None,
    Operator,
    Archwing,
    KDrive,
}

/// Live capability snapshot sensed from `wf_mem` and passed into `wf_autopilot`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CapabilitySnapshot {
    pub frame: FrameKind,
    pub vehicle: VehicleKind,
    pub operator_available: bool,
    pub archwing_gear_ready: bool,
    pub kdrive_gear_ready: bool,
    pub carrying_item: bool,
    pub nullified: bool,
    pub frame_energy: f32,
    pub operator_energy: f32,
    pub speed_buff_remaining_s: f32,
}

impl Default for CapabilitySnapshot {
    fn default() -> Self {
        Self {
            frame: FrameKind::Generic,
            vehicle: VehicleKind::None,
            operator_available: true,
            archwing_gear_ready: true,
            kdrive_gear_ready: true,
            carrying_item: false,
            nullified: false,
            frame_energy: 150.0,
            operator_energy: 100.0,
            speed_buff_remaining_s: 0.0,
        }
    }
}

/// User-selectable console hacking policy in Overlay & Dev API.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HackMode {
    #[default]
    AutoCipherWithFallback,
    CipherOnly,
    ManualSolverOnly,
}

/// Console puzzle family detected when a `CipherAction` opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HackFaction {
    #[default]
    Unknown,
    Grineer,
    Corpus,
    Narmer,
}

/// Active 2D cursor-driven UI modal or console puzzle state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiModalState {
    #[default]
    None,
    EndlessVote { completed_rotations: u32 },
    HubBountyBoard { bounty_tier: u8 },
    ConsoleHack { faction: HackFaction, ciphers_blocked: bool },
}

/// Prioritized universal mission objective atoms (`P0..P7`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TaskAtomKind {
    UiModalAndMinigame = 0,
    EmergencyUnblock = 1,
    CarryToSocket = 2,
    InteractObjective = 3,
    ChaseKill = 4,
    HoldOrClearZone = 5,
    ExploreBountyStage = 6,
    #[default]
    Extract = 7,
}

/// Output of `MissionDirector` for the current planner tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TaskDirective {
    pub atom: TaskAtomKind,
    pub goal_pos: Option<[f32; 3]>,
    pub interact_radius_m: Option<f32>,
    pub phase_label: String,
    pub target_rotations: u32,
    pub completed_rotations: u32,
    pub hack_mode: HackMode,
    pub bounty_tier: u8,
    pub ui_modal: UiModalState,
    pub suppress_side_combat: bool,
}

impl Default for TaskDirective {
    fn default() -> Self {
        Self {
            atom: TaskAtomKind::Extract,
            goal_pos: None,
            interact_radius_m: None,
            phase_label: String::new(),
            target_rotations: 1,
            completed_rotations: 0,
            hack_mode: HackMode::AutoCipherWithFallback,
            bounty_tier: 1,
            ui_modal: UiModalState::None,
            suppress_side_combat: false,
        }
    }
}

/// Camera / cursor ownership mode between 3D steering and 2D modal clicking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum CursorMode {
    #[default]
    Relative3DCamera,
    AbsoluteUiCursor {
        norm_x: f32,
        norm_y: f32,
        click_left: bool,
        click_right: bool,
    },
}

/// Parsed gear-wheel & hotkey configuration (`config/keybinds.toml`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindsConfig {
    pub toggle_autopilot: String,
    pub archwing_launcher: String,
    pub kdrive_launcher: String,
    pub cipher_hotkey: String,
    pub transference_key: String,
    pub interact_key: String,
}

impl Default for KeybindsConfig {
    fn default() -> Self {
        Self {
            toggle_autopilot: "F6".into(),
            archwing_launcher: "F9".into(),
            kdrive_launcher: "F10".into(),
            cipher_hotkey: "Y".into(),
            transference_key: "5".into(),
            interact_key: "X".into(),
        }
    }
}

impl KeybindsConfig {
    pub fn parse_toml_subset(src: &str) -> Self {
        let mut cfg = Self::default();
        for raw in src.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once('=') else { continue };
            let val = v.trim().trim_matches('"').trim_matches('\'').to_owned();
            if val.is_empty() {
                continue;
            }
            match k.trim() {
                "toggle_autopilot" => cfg.toggle_autopilot = val,
                "archwing_launcher" => cfg.archwing_launcher = val,
                "kdrive_launcher" => cfg.kdrive_launcher = val,
                "cipher_hotkey" => cfg.cipher_hotkey = val,
                "transference_key" => cfg.transference_key = val,
                "interact_key" => cfg.interact_key = val,
                _ => {}
            }
        }
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_atom_priority_orders_ui_modal_before_extraction() {
        assert!(TaskAtomKind::UiModalAndMinigame < TaskAtomKind::EmergencyUnblock);
        assert!(TaskAtomKind::EmergencyUnblock < TaskAtomKind::CarryToSocket);
        assert!(TaskAtomKind::CarryToSocket < TaskAtomKind::Extract);
    }

    #[test]
    fn keybinds_subset_parser_reads_overrides_and_ignores_comments() {
        let txt = "# comment\narchwing_launcher = \"F8\"\ncipher_hotkey = 'Z'\n";
        let cfg = KeybindsConfig::parse_toml_subset(txt);
        assert_eq!(cfg.archwing_launcher, "F8");
        assert_eq!(cfg.cipher_hotkey, "Z");
        assert_eq!(cfg.kdrive_launcher, "F10");
    }
}

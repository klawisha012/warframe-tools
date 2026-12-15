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
    Saryn,
}

/// Active non-Warframe vehicle or transference avatar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehicleKind {
    #[default]
    None,
    Operator,
    Archwing,
    KDrive,
    Necramech,
}

/// Source for selecting which Warframe's mobility abilities may be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameSourceMode {
    #[default]
    Auto,
    Manual(FrameKind),
    AbilitiesOff,
}

/// Per-frame ability permissions for the 7 supported mobility Warframes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct FrameAbilityToggles {
    pub titania: bool,
    pub wukong: bool,
    pub nova: bool,
    pub volt: bool,
    pub gauss: bool,
    pub zephyr: bool,
    pub saryn: bool,
}

impl FrameAbilityToggles {
    pub const fn default_const() -> Self {
        Self {
            titania: true,
            wukong: true,
            nova: true,
            volt: true,
            gauss: true,
            zephyr: true,
            saryn: true,
        }
    }
}

impl Default for FrameAbilityToggles {
    fn default() -> Self {
        Self::default_const()
    }
}

/// User-controlled locomotion policy separating vehicle permissions from frame abilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct LocomotionPolicy {
    pub allow_operator: bool,
    pub allow_archwing: bool,
    pub allow_kdrive: bool,
    pub frame_source: FrameSourceMode,
    pub frames: FrameAbilityToggles,
}

impl Default for LocomotionPolicy {
    fn default() -> Self {
        Self::default_const()
    }
}

impl LocomotionPolicy {
    pub const fn default_const() -> Self {
        Self {
            allow_operator: false,
            allow_archwing: true,
            allow_kdrive: true,
            frame_source: FrameSourceMode::Auto,
            frames: FrameAbilityToggles::default_const(),
        }
    }

    pub const fn effective_frame(&self, detected: FrameKind) -> FrameKind {
        match self.frame_source {
            FrameSourceMode::Auto => detected,
            FrameSourceMode::Manual(frame) => frame,
            FrameSourceMode::AbilitiesOff => FrameKind::Generic,
        }
    }

    pub const fn frame_ability_enabled(&self, frame: FrameKind) -> bool {
        if matches!(self.frame_source, FrameSourceMode::AbilitiesOff) {
            return false;
        }
        match frame {
            FrameKind::Generic => false,
            FrameKind::Titania => self.frames.titania,
            FrameKind::Wukong => self.frames.wukong,
            FrameKind::Nova => self.frames.nova,
            FrameKind::Volt => self.frames.volt,
            FrameKind::Gauss => self.frames.gauss,
            FrameKind::Zephyr => self.frames.zephyr,
            FrameKind::Saryn => self.frames.saryn,
        }
    }

    pub fn parse_frame_source(s: &str) -> Option<FrameSourceMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(FrameSourceMode::Auto),
            "abilities_off" | "none" | "off" | "parkour" => Some(FrameSourceMode::AbilitiesOff),
            "titania" => Some(FrameSourceMode::Manual(FrameKind::Titania)),
            "wukong" => Some(FrameSourceMode::Manual(FrameKind::Wukong)),
            "nova" => Some(FrameSourceMode::Manual(FrameKind::Nova)),
            "volt" => Some(FrameSourceMode::Manual(FrameKind::Volt)),
            "gauss" => Some(FrameSourceMode::Manual(FrameKind::Gauss)),
            "zephyr" => Some(FrameSourceMode::Manual(FrameKind::Zephyr)),
            "saryn" => Some(FrameSourceMode::Manual(FrameKind::Saryn)),
            _ => None,
        }
    }

    pub const fn format_frame_source(mode: FrameSourceMode) -> &'static str {
        match mode {
            FrameSourceMode::Auto => "auto",
            FrameSourceMode::AbilitiesOff | FrameSourceMode::Manual(FrameKind::Generic) => {
                "abilities_off"
            }
            FrameSourceMode::Manual(FrameKind::Titania) => "titania",
            FrameSourceMode::Manual(FrameKind::Wukong) => "wukong",
            FrameSourceMode::Manual(FrameKind::Nova) => "nova",
            FrameSourceMode::Manual(FrameKind::Volt) => "volt",
            FrameSourceMode::Manual(FrameKind::Gauss) => "gauss",
            FrameSourceMode::Manual(FrameKind::Zephyr) => "zephyr",
            FrameSourceMode::Manual(FrameKind::Saryn) => "saryn",
        }
    }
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

/// Automated choice policy for endless mission Stay/Extract vote screens (`DefenseReward.swf`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndlessVoteMode {
    #[default]
    Off,
    Continue,
    Extract,
}

impl EndlessVoteMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Continue => "continue",
            Self::Extract => "extract",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "disabled" | "none" => Some(Self::Off),
            "continue" | "battle" | "stay" => Some(Self::Continue),
            "extract" | "leave" => Some(Self::Extract),
            _ => None,
        }
    }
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
#[serde(default)]
pub struct KeybindsConfig {
    // Global bot control hotkeys (empty/`None` = unbound).
    pub toggle_autopilot: String,
    pub toggle_combat: Option<String>,
    pub toggle_auto_aim: Option<String>,
    pub toggle_autofire: Option<String>,
    pub toggle_abilities: Option<String>,
    pub toggle_esp: Option<String>,
    pub cancel_hotkey: Option<String>,
    pub shutdown_hotkey: Option<String>,
    pub toggle_overlay: Option<String>,

    // In-game Warframe keybinds (sent via hardware scan codes).
    pub archwing_launcher: String,
    pub kdrive_launcher: String,
    pub cipher_hotkey: String,
    pub transference_key: String,
    pub interact_key: String,
    pub ability_1: String,
    pub ability_2: String,
    pub ability_3: String,
    pub ability_4: String,
}

impl Default for KeybindsConfig {
    fn default() -> Self {
        Self {
            toggle_autopilot: "F8".into(),
            toggle_combat: Some("F7".into()),
            toggle_auto_aim: None,
            toggle_autofire: None,
            toggle_abilities: None,
            toggle_esp: None,
            cancel_hotkey: None,
            shutdown_hotkey: Some("End".into()),
            toggle_overlay: Some("Insert".into()),
            archwing_launcher: "F9".into(),
            kdrive_launcher: "F10".into(),
            cipher_hotkey: "Y".into(),
            transference_key: "5".into(),
            interact_key: "X".into(),
            ability_1: "1".into(),
            ability_2: "2".into(),
            ability_3: "3".into(),
            ability_4: "4".into(),
        }
    }
}

impl KeybindsConfig {
    pub fn parse_toml_subset(src: &str) -> Self {
        let mut cfg = Self::default();
        for raw in src.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'').trim().to_owned();
            if val.is_empty() {
                match key {
                    "toggle_autopilot" | "hotkey" => cfg.toggle_autopilot.clear(),
                    "toggle_combat" | "combat_hotkey" => cfg.toggle_combat = None,
                    "toggle_auto_aim" => cfg.toggle_auto_aim = None,
                    "toggle_autofire" => cfg.toggle_autofire = None,
                    "toggle_abilities" | "abilities_hotkey" => cfg.toggle_abilities = None,
                    "toggle_esp" => cfg.toggle_esp = None,
                    "cancel_hotkey" => cfg.cancel_hotkey = None,
                    "shutdown_hotkey" => cfg.shutdown_hotkey = None,
                    "toggle_overlay" => cfg.toggle_overlay = None,
                    _ => {}
                }
                continue;
            }
            match key {
                "toggle_autopilot" | "hotkey" => cfg.toggle_autopilot = val,
                "toggle_combat" | "combat_hotkey" => cfg.toggle_combat = Some(val),
                "toggle_auto_aim" => cfg.toggle_auto_aim = Some(val),
                "toggle_autofire" => cfg.toggle_autofire = Some(val),
                "toggle_abilities" | "abilities_hotkey" => cfg.toggle_abilities = Some(val),
                "toggle_esp" => cfg.toggle_esp = Some(val),
                "cancel_hotkey" => cfg.cancel_hotkey = Some(val),
                "shutdown_hotkey" => cfg.shutdown_hotkey = Some(val),
                "toggle_overlay" => cfg.toggle_overlay = Some(val),
                "archwing_launcher" => cfg.archwing_launcher = val,
                "kdrive_launcher" => cfg.kdrive_launcher = val,
                "cipher_hotkey" => cfg.cipher_hotkey = val,
                "transference_key" => cfg.transference_key = val,
                "interact_key" => cfg.interact_key = val,
                "ability_1" => cfg.ability_1 = val,
                "ability_2" => cfg.ability_2 = val,
                "ability_3" => cfg.ability_3 = val,
                "ability_4" => cfg.ability_4 = val,
                _ => {}
            }
        }
        cfg
    }

    /// Flat TOML entries for atomic `config/keybinds.toml` persistence.
    pub fn toml_entries(&self) -> Vec<(&'static str, String)> {
        let opt = |v: &Option<String>| format!("\"{}\"", v.as_deref().unwrap_or(""));
        vec![
            ("toggle_autopilot", format!("\"{}\"", self.toggle_autopilot)),
            ("toggle_combat", opt(&self.toggle_combat)),
            ("toggle_auto_aim", opt(&self.toggle_auto_aim)),
            ("toggle_autofire", opt(&self.toggle_autofire)),
            ("toggle_abilities", opt(&self.toggle_abilities)),
            ("toggle_esp", opt(&self.toggle_esp)),
            ("cancel_hotkey", opt(&self.cancel_hotkey)),
            ("shutdown_hotkey", opt(&self.shutdown_hotkey)),
            ("toggle_overlay", opt(&self.toggle_overlay)),
            ("archwing_launcher", format!("\"{}\"", self.archwing_launcher)),
            ("kdrive_launcher", format!("\"{}\"", self.kdrive_launcher)),
            ("cipher_hotkey", format!("\"{}\"", self.cipher_hotkey)),
            ("transference_key", format!("\"{}\"", self.transference_key)),
            ("interact_key", format!("\"{}\"", self.interact_key)),
            ("ability_1", format!("\"{}\"", self.ability_1)),
            ("ability_2", format!("\"{}\"", self.ability_2)),
            ("ability_3", format!("\"{}\"", self.ability_3)),
            ("ability_4", format!("\"{}\"", self.ability_4)),
        ]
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
        assert_eq!(cfg.ability_1, "1");
        assert_eq!(cfg.ability_2, "2");
        assert_eq!(cfg.ability_3, "3");
        assert_eq!(cfg.ability_4, "4");
        assert_eq!(cfg.toggle_abilities, None);
    }

    #[test]
    fn keybinds_subset_parser_handles_ability_keys_and_toggle_hotkey() {
        let with_toggle = "\
ability_1 = \"Q\"
ability_2 = 'E'
ability_3 = \"R\" # inline comment
ability_4 = \"F\"
toggle_abilities = \"F7\"
";
        let cfg = KeybindsConfig::parse_toml_subset(with_toggle);
        assert_eq!(cfg.ability_1, "Q");
        assert_eq!(cfg.ability_2, "E");
        assert_eq!(cfg.ability_3, "R");
        assert_eq!(cfg.ability_4, "F");
        assert_eq!(cfg.toggle_abilities.as_deref(), Some("F7"));

        let empty_toggle = "toggle_abilities = \"\"\nability_1 = \"\"\n";
        let cfg_empty = KeybindsConfig::parse_toml_subset(empty_toggle);
        assert_eq!(cfg_empty.toggle_abilities, None);
        assert_eq!(cfg_empty.ability_1, "1");

        let cleared_toggle = "toggle_abilities = \"F7\"\ntoggle_abilities = \"\"\n";
        assert_eq!(KeybindsConfig::parse_toml_subset(cleared_toggle).toggle_abilities, None);

        let from_empty_json: KeybindsConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty_json, KeybindsConfig::default());
    }

    #[test]
    fn vehicle_kind_necramech_serde_roundtrip() {
        let encoded = serde_json::to_string(&VehicleKind::Necramech).unwrap();
        assert_eq!(encoded, r#""Necramech""#);
        let decoded: VehicleKind = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, VehicleKind::Necramech);
    }

    #[test]
    fn locomotion_policy_defaults_disable_operator_and_enable_all_frames() {
        let def = LocomotionPolicy::default();
        let cdef = LocomotionPolicy::default_const();
        assert_eq!(def, cdef);
        assert!(!def.allow_operator);
        assert!(def.allow_archwing);
        assert!(def.allow_kdrive);
        assert_eq!(def.frame_source, FrameSourceMode::Auto);
        assert_eq!(def.frames, FrameAbilityToggles::default_const());
        assert!(def.frames.titania);
        assert!(def.frames.wukong);
        assert!(def.frames.nova);
        assert!(def.frames.volt);
        assert!(def.frames.gauss);
        assert!(def.frames.zephyr);
    }

    #[test]
    fn locomotion_policy_effective_frame_and_ability_gating() {
        let mut policy = LocomotionPolicy::default();
        assert_eq!(policy.effective_frame(FrameKind::Titania), FrameKind::Titania);
        assert_eq!(policy.effective_frame(FrameKind::Generic), FrameKind::Generic);
        assert!(policy.frame_ability_enabled(FrameKind::Titania));
        assert!(!policy.frame_ability_enabled(FrameKind::Generic));

        policy.frames.titania = false;
        assert!(!policy.frame_ability_enabled(FrameKind::Titania));
        assert!(policy.frame_ability_enabled(FrameKind::Wukong));

        policy.frame_source = FrameSourceMode::Manual(FrameKind::Volt);
        assert_eq!(policy.effective_frame(FrameKind::Titania), FrameKind::Volt);
        assert!(policy.frame_ability_enabled(FrameKind::Volt));

        policy.frame_source = FrameSourceMode::AbilitiesOff;
        assert_eq!(policy.effective_frame(FrameKind::Wukong), FrameKind::Generic);
        assert!(!policy.frame_ability_enabled(FrameKind::Wukong));
        assert!(!policy.frame_ability_enabled(FrameKind::Volt));
    }

    #[test]
    fn locomotion_policy_frame_source_parse_and_format_roundtrip() {
        let canonical = [
            ("auto", FrameSourceMode::Auto),
            ("abilities_off", FrameSourceMode::AbilitiesOff),
            ("titania", FrameSourceMode::Manual(FrameKind::Titania)),
            ("wukong", FrameSourceMode::Manual(FrameKind::Wukong)),
            ("nova", FrameSourceMode::Manual(FrameKind::Nova)),
            ("volt", FrameSourceMode::Manual(FrameKind::Volt)),
            ("gauss", FrameSourceMode::Manual(FrameKind::Gauss)),
            ("zephyr", FrameSourceMode::Manual(FrameKind::Zephyr)),
        ];
        for (label, mode) in canonical {
            assert_eq!(LocomotionPolicy::parse_frame_source(label), Some(mode));
            assert_eq!(LocomotionPolicy::format_frame_source(mode), label);
        }
        for alias in ["none", "off", "parkour", "  Abilities_Off "] {
            assert_eq!(
                LocomotionPolicy::parse_frame_source(alias),
                Some(FrameSourceMode::AbilitiesOff)
            );
        }
        assert_eq!(
            LocomotionPolicy::parse_frame_source(" Titania "),
            Some(FrameSourceMode::Manual(FrameKind::Titania))
        );
        assert_eq!(LocomotionPolicy::parse_frame_source("unknown"), None);
    }

    #[test]
    fn locomotion_policy_serde_defaults_and_roundtrip() {
        let from_empty: LocomotionPolicy = serde_json::from_str("{}").unwrap();
        assert_eq!(from_empty, LocomotionPolicy::default());

        let custom = LocomotionPolicy {
            allow_operator: true,
            allow_archwing: false,
            allow_kdrive: true,
            frame_source: FrameSourceMode::Manual(FrameKind::Nova),
            frames: FrameAbilityToggles {
                nova: false,
                zephyr: false,
                ..FrameAbilityToggles::default()
            },
        };
        let encoded = serde_json::to_string(&custom).unwrap();
        let decoded: LocomotionPolicy = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, custom);
    }
}

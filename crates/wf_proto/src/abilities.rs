//! Wire & config contracts for the memory-driven Ability System (ADR-0031).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Active combat avatar form governing which 4-slot ability profile applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvatarForm {
    #[default]
    Warframe,
    Archwing,
    Necramech,
    Operator,
}

/// Per-slot automation rule mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AbilityRuleMode {
    #[default]
    Off,
    /// Recast when active remaining duration is `<= threshold_s` (`0.0` = recast on expiry).
    Upkeep { threshold_s: f32 },
    /// Maintain channeled or toggled abilities.
    KeepActive,
    /// Cast on a fixed interval even when memory telemetry is unavailable.
    Periodic { interval_s: f32 },
}

fn default_hold_ms() -> u32 {
    500
}

/// Key input gesture used to trigger an ability slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CastGesture {
    #[default]
    Tap,
    /// Held cast (`hold_ms` clamped to `150..=2000` by controller, default `500`).
    Hold {
        #[serde(default = "default_hold_ms")]
        hold_ms: u32,
    },
}

/// Configuration rule for a single ability slot (`1..=4`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbilitySlotRule {
    pub mode: AbilityRuleMode,
    pub gesture: CastGesture,
    pub min_energy: f32,
    pub auto_start: bool,
}

impl Default for AbilitySlotRule {
    fn default() -> Self {
        Self {
            mode: AbilityRuleMode::Off,
            gesture: CastGesture::Tap,
            min_energy: 25.0,
            auto_start: false,
        }
    }
}

/// Four-slot rule profile bound to a normalized `(AvatarForm, suit)` key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbilityProfile {
    pub slots: [AbilitySlotRule; 4],
}

/// Persisted configuration for `config/abilities.json` and preset overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbilitySystemConfig {
    pub version: u32,
    pub enabled: bool,
    pub profiles: BTreeMap<String, AbilityProfile>,
}

impl Default for AbilitySystemConfig {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: false,
            profiles: BTreeMap::new(),
        }
    }
}

/// Live read-only memory telemetry for one ability slot (fail-closed `Unavailable`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AbilitySlotTelemetry {
    #[default]
    Unavailable,
    Ready {
        active: bool,
        remaining_s: f32,
        cooldown_s: f32,
        channeled: bool,
        usable: bool,
    },
}

/// Controller decision status for one ability slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotRuntimeStatus {
    #[default]
    Disabled,
    MemUnavailable,
    WaitingForManualCast,
    Armed,
    PolicyOwned,
    GuardBlocked,
    LowEnergy,
    Lockout,
    Casting,
}

/// Wire snapshot of a single ability slot exposed via Dev HTTP API & Overlay.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbilitySlotStateDto {
    pub slot: u8,
    pub telemetry: AbilitySlotTelemetry,
    pub status: SlotRuntimeStatus,
    pub armed: bool,
    pub rule: AbilitySlotRule,
}

/// Live runtime state of the Ability System exposed in `GET /state` and `GET /abilities`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AbilitySystemStateDto {
    pub enabled: bool,
    pub form: AvatarForm,
    pub suit_class: Option<String>,
    pub active_profile_key: String,
    pub in_combat_zone: bool,
    pub guard_reason: Option<String>,
    pub slots: [AbilitySlotStateDto; 4],
}

const SUIT_SUFFIXES: &[&str] = &[
    "powersuit",
    "flightjetpack",
    "archwingsuit",
    "necramechavatar",
    "necramechsuit",
    "vehicleavatar",
    "operatoravatar",
    "necramech",
    "archwing",
    "jetpack",
    "avatar",
    "suit",
    "mech",
    "prime",
    "umbra",
];

fn is_generic_suit_token(token: &str) -> bool {
    matches!(
        token,
        "" | "default"
            | "unknown"
            | "none"
            | "entity"
            | "avatar"
            | "tenno"
            | "lotus"
            | "player"
            | "operator"
            | "combatoperator"
            | "combatoperatoravatar"
            | "drifter"
            | "warframe"
            | "powersuit"
            | "archwing"
            | "jetpack"
            | "flightjetpack"
            | "necramech"
            | "mech"
            | "vehicle"
            | "kdrive"
    )
}

/// Normalize a raw Warframe/Archwing/Necramech class name to a lowercase base suit identifier,
/// collapsing Prime and Umbra variants into the same key and returning `None` for generic/empty names.
pub fn normalize_suit_base_name(raw_suit_class: &str) -> Option<String> {
    let leaf = raw_suit_class
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    let mut normalized: String = leaf
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();

    if is_generic_suit_token(&normalized) {
        return None;
    }

    loop {
        if is_generic_suit_token(&normalized) {
            return None;
        }
        let mut stripped = false;
        for suffix in SUIT_SUFFIXES {
            if let Some(stem) = normalized.strip_suffix(suffix) {
                normalized = stem.to_owned();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }

    if is_generic_suit_token(&normalized) {
        None
    } else {
        Some(normalized)
    }
}

/// Return the fallback profile key for a given `AvatarForm`.
pub fn default_profile_key(form: AvatarForm) -> &'static str {
    match form {
        AvatarForm::Warframe => "warframe:default",
        AvatarForm::Archwing => "archwing:default",
        AvatarForm::Necramech => "necramech:default",
        AvatarForm::Operator => "operator:default",
    }
}

/// Build the canonical `<form>:<base_suit>` profile key (falling back to `<form>:default`).
pub fn normalize_suit_key(form: AvatarForm, raw_suit_class: Option<&str>) -> String {
    if form == AvatarForm::Operator {
        return default_profile_key(AvatarForm::Operator).to_owned();
    }
    let Some(base) = raw_suit_class.and_then(normalize_suit_base_name) else {
        return default_profile_key(form).to_owned();
    };
    let prefix = match form {
        AvatarForm::Warframe => "warframe",
        AvatarForm::Archwing => "archwing",
        AvatarForm::Necramech => "necramech",
        AvatarForm::Operator => "operator",
    };
    format!("{prefix}:{base}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_frozen_contract() {
        assert_eq!(AvatarForm::default(), AvatarForm::Warframe);
        assert_eq!(AbilityRuleMode::default(), AbilityRuleMode::Off);
        assert_eq!(CastGesture::default(), CastGesture::Tap);
        assert_eq!(AbilitySlotTelemetry::default(), AbilitySlotTelemetry::Unavailable);
        assert_eq!(SlotRuntimeStatus::default(), SlotRuntimeStatus::Disabled);

        let rule = AbilitySlotRule::default();
        assert_eq!(rule.mode, AbilityRuleMode::Off);
        assert_eq!(rule.gesture, CastGesture::Tap);
        assert_eq!(rule.min_energy, 25.0);
        assert!(!rule.auto_start);

        let profile = AbilityProfile::default();
        assert_eq!(profile.slots, [AbilitySlotRule::default(); 4]);

        let cfg = AbilitySystemConfig::default();
        assert_eq!(cfg.version, 1);
        assert!(!cfg.enabled);
        assert!(cfg.profiles.is_empty());

        let state = AbilitySystemStateDto::default();
        assert!(!state.enabled);
        assert_eq!(state.form, AvatarForm::Warframe);
        assert_eq!(state.suit_class, None);
        assert_eq!(state.active_profile_key, "");
        assert!(!state.in_combat_zone);
        assert_eq!(state.guard_reason, None);
        assert_eq!(state.slots.len(), 4);
    }

    #[test]
    fn serde_empty_json_populates_defaults() {
        let rule: AbilitySlotRule = serde_json::from_str("{}").unwrap();
        assert_eq!(rule, AbilitySlotRule::default());

        let profile: AbilityProfile = serde_json::from_str("{}").unwrap();
        assert_eq!(profile, AbilityProfile::default());

        let cfg: AbilitySystemConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg, AbilitySystemConfig::default());

        let slot_state: AbilitySlotStateDto = serde_json::from_str("{}").unwrap();
        assert_eq!(slot_state, AbilitySlotStateDto::default());

        let sys_state: AbilitySystemStateDto = serde_json::from_str("{}").unwrap();
        assert_eq!(sys_state, AbilitySystemStateDto::default());

        let hold_default: CastGesture = serde_json::from_str(r#"{"kind":"hold"}"#).unwrap();
        assert_eq!(hold_default, CastGesture::Hold { hold_ms: 500 });
    }

    #[test]
    fn serde_tagged_enums_and_full_config_roundtrip() {
        assert_eq!(
            serde_json::to_string(&AvatarForm::Necramech).unwrap(),
            r#""necramech""#
        );
        assert_eq!(
            serde_json::to_string(&AbilityRuleMode::Upkeep { threshold_s: 2.0 }).unwrap(),
            r#"{"kind":"upkeep","threshold_s":2.0}"#
        );
        assert_eq!(
            serde_json::to_string(&AbilityRuleMode::KeepActive).unwrap(),
            r#"{"kind":"keep_active"}"#
        );
        assert_eq!(
            serde_json::to_string(&AbilityRuleMode::Periodic { interval_s: 15.0 }).unwrap(),
            r#"{"kind":"periodic","interval_s":15.0}"#
        );
        assert_eq!(
            serde_json::to_string(&CastGesture::Tap).unwrap(),
            r#"{"kind":"tap"}"#
        );
        assert_eq!(
            serde_json::to_string(&CastGesture::Hold { hold_ms: 650 }).unwrap(),
            r#"{"kind":"hold","hold_ms":650}"#
        );
        assert_eq!(
            serde_json::to_string(&AbilitySlotTelemetry::Unavailable).unwrap(),
            r#"{"status":"unavailable"}"#
        );
        assert_eq!(
            serde_json::to_string(&SlotRuntimeStatus::WaitingForManualCast).unwrap(),
            r#""waiting_for_manual_cast""#
        );

        let mut profiles = BTreeMap::new();
        profiles.insert(
            "warframe:saryn".into(),
            AbilityProfile {
                slots: [
                    AbilitySlotRule {
                        mode: AbilityRuleMode::Upkeep { threshold_s: 2.0 },
                        gesture: CastGesture::Hold { hold_ms: 500 },
                        min_energy: 50.0,
                        auto_start: true,
                    },
                    AbilitySlotRule {
                        mode: AbilityRuleMode::KeepActive,
                        gesture: CastGesture::Tap,
                        min_energy: 25.0,
                        auto_start: false,
                    },
                    AbilitySlotRule {
                        mode: AbilityRuleMode::Periodic { interval_s: 30.0 },
                        gesture: CastGesture::Tap,
                        min_energy: 75.0,
                        auto_start: false,
                    },
                    AbilitySlotRule::default(),
                ],
            },
        );
        let cfg = AbilitySystemConfig {
            version: 1,
            enabled: true,
            profiles,
        };
        let encoded = serde_json::to_string(&cfg).unwrap();
        let decoded: AbilitySystemConfig = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, cfg);

        let state = AbilitySystemStateDto {
            enabled: true,
            form: AvatarForm::Warframe,
            suit_class: Some("SarynPrimePowerSuit".into()),
            active_profile_key: "warframe:saryn".into(),
            in_combat_zone: true,
            guard_reason: None,
            slots: [
                AbilitySlotStateDto {
                    slot: 1,
                    telemetry: AbilitySlotTelemetry::Ready {
                        active: true,
                        remaining_s: 1.75,
                        cooldown_s: 0.0,
                        channeled: false,
                        usable: true,
                    },
                    status: SlotRuntimeStatus::Armed,
                    armed: true,
                    rule: cfg.profiles["warframe:saryn"].slots[0],
                },
                AbilitySlotStateDto {
                    slot: 2,
                    status: SlotRuntimeStatus::PolicyOwned,
                    ..AbilitySlotStateDto::default()
                },
                AbilitySlotStateDto {
                    slot: 3,
                    status: SlotRuntimeStatus::LowEnergy,
                    ..AbilitySlotStateDto::default()
                },
                AbilitySlotStateDto {
                    slot: 4,
                    status: SlotRuntimeStatus::MemUnavailable,
                    ..AbilitySlotStateDto::default()
                },
            ],
        };
        let state_json = serde_json::to_string(&state).unwrap();
        let state_rt: AbilitySystemStateDto = serde_json::from_str(&state_json).unwrap();
        assert_eq!(state_rt, state);
    }

    #[test]
    fn default_profile_keys_cover_all_avatar_forms() {
        assert_eq!(default_profile_key(AvatarForm::Warframe), "warframe:default");
        assert_eq!(default_profile_key(AvatarForm::Archwing), "archwing:default");
        assert_eq!(default_profile_key(AvatarForm::Necramech), "necramech:default");
        assert_eq!(default_profile_key(AvatarForm::Operator), "operator:default");
    }

    #[test]
    fn normalize_suit_key_collapses_prime_and_handles_all_forms() {
        // Warframes: standard, Prime, Umbra, Lotus path
        assert_eq!(normalize_suit_base_name("SarynPowerSuit").as_deref(), Some("saryn"));
        assert_eq!(normalize_suit_base_name("SarynPrimePowerSuit").as_deref(), Some("saryn"));
        assert_eq!(
            normalize_suit_key(AvatarForm::Warframe, Some("SarynPowerSuit")),
            "warframe:saryn"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Warframe, Some("SarynPrimePowerSuit")),
            "warframe:saryn"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Warframe, Some("/Lotus/Powersuits/Saryn/SarynPrimePowerSuit")),
            "warframe:saryn"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Warframe, Some("ExcaliburUmbraPowerSuit")),
            "warframe:excalibur"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Warframe, Some("Volt Prime")),
            "warframe:volt"
        );

        // Archwings
        assert_eq!(
            normalize_suit_key(AvatarForm::Archwing, Some("AmeshaFlightJetPack")),
            "archwing:amesha"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Archwing, Some("OdonataPrimeFlightJetPack")),
            "archwing:odonata"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Archwing, Some("OdonataArchwingSuit")),
            "archwing:odonata"
        );

        // Necramechs
        assert_eq!(
            normalize_suit_key(AvatarForm::Necramech, Some("VoidrigNecramechAvatar")),
            "necramech:voidrig"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Necramech, Some("BonewidowNecramech")),
            "necramech:bonewidow"
        );

        // Operator always maps to operator:default
        assert_eq!(
            normalize_suit_key(AvatarForm::Operator, Some("Operator")),
            "operator:default"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Operator, Some("CombatOperatorAvatar")),
            "operator:default"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Operator, Some("DrifterAvatar")),
            "operator:default"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Operator, None),
            "operator:default"
        );
    }

    #[test]
    fn normalize_suit_key_falls_back_on_empty_generic_or_unknown_inputs() {
        for raw in [
            "",
            "   ",
            "---",
            "PowerSuit",
            "PrimePowerSuit",
            "FlightJetPack",
            "LotusArchwing",
            "NecramechAvatar",
            "LotusVehicleAvatar",
            "TennoAvatar",
            "CombatOperatorAvatar",
            "Unknown",
            "default",
            "None",
        ] {
            assert_eq!(
                normalize_suit_base_name(raw),
                None,
                "expected None for generic/empty suit name '{raw}'"
            );
        }

        assert_eq!(normalize_suit_key(AvatarForm::Warframe, None), "warframe:default");
        assert_eq!(normalize_suit_key(AvatarForm::Warframe, Some("")), "warframe:default");
        assert_eq!(
            normalize_suit_key(AvatarForm::Warframe, Some("PowerSuit")),
            "warframe:default"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Archwing, Some("FlightJetPack")),
            "archwing:default"
        );
        assert_eq!(
            normalize_suit_key(AvatarForm::Necramech, Some("Unknown")),
            "necramech:default"
        );
    }
}

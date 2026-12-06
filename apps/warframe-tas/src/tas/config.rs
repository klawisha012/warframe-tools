//! Unified TAS configuration schema, TOML subset parsing, HTTP `/tune` JSON
//! projection/patching, clamping rules, and atomic `config/tas.toml` persistence.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};
use wf_autopilot::abilities::AbilityBuildParams;
use wf_autopilot::director::DirectorConfig;
use wf_autopilot::{FireMode, LoadoutPolicy, MovementProfile, NavigationMode, TasMpcConfig, WeaponSpec};
use wf_proto::{HackMode, LocomotionPolicy};

use crate::tas::engine::{
    default_director_cfg, default_live_mpc_cfg, parse_hack_mode, parse_nav_mode, parse_profile,
    parse_vk_code,
};

static TOML_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

const LOCOMOTION_KEYS: [&str; 11] = [
    "allow_operator",
    "allow_archwing",
    "allow_kdrive",
    "frame_source",
    "allow_titania",
    "allow_wukong",
    "allow_nova",
    "allow_volt",
    "allow_gauss",
    "allow_zephyr",
    "allow_saryn",
];

#[derive(Clone, Debug)]
pub struct UnifiedTasConfig {
    pub on: bool,
    pub hotkey: u32,
    pub profile: MovementProfile,
    pub abilities: AbilityBuildParams,
    pub mpc_cfg: TasMpcConfig,
    pub locomotion: LocomotionPolicy,
    pub combat_on: bool,
    pub auto_aim: bool,
    pub autofire: bool,
    pub loadout: LoadoutPolicy,
    pub record_replay: bool,
    pub director_enabled: bool,
    pub director_cfg: DirectorConfig,
    pub auto_capabilities: bool,
    pub nav_mode: NavigationMode,
    pub use_indoor_navmesh: bool,
}

impl UnifiedTasConfig {
    pub const fn default_const() -> Self {
        Self {
            on: false,
            hotkey: 0x75, // F6
            profile: MovementProfile::UniversalParkour,
            abilities: AbilityBuildParams::default_const(),
            mpc_cfg: default_live_mpc_cfg(),
            locomotion: LocomotionPolicy::default_const(),
            combat_on: true,
            auto_aim: true,
            autofire: true,
            loadout: LoadoutPolicy {
                allow_primary: true,
                allow_secondary: true,
                allow_melee: false,
                primary: WeaponSpec {
                    fire_mode: FireMode::Semi,
                    proj_speed_m_s: 110.0,
                    range_m: 45.0,
                },
                secondary: WeaponSpec {
                    fire_mode: FireMode::Auto,
                    proj_speed_m_s: 0.0,
                    range_m: 35.0,
                },
                melee_range_m: 2.6,
                grate_range_m: 15.0,
            },
            record_replay: true,
            director_enabled: true,
            director_cfg: default_director_cfg(),
            auto_capabilities: true,
            nav_mode: NavigationMode::HudWaypointLocal3D,
            use_indoor_navmesh: true,
        }
    }

    /// Returns `true` if `key` belongs to the persisted `LocomotionPolicy` subset.
    pub fn is_locomotion_key(key: &str) -> bool {
        LOCOMOTION_KEYS.contains(&key)
    }

    /// Applies flat `key = value` TOML overrides (comments `# ...` ignored, unknown keys skipped).
    pub fn apply_toml_str(&mut self, text: &str) {
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if val.is_empty() {
                continue;
            }
            let _ = self.apply_field(k.trim(), ConfigVal::Toml(val));
        }
    }

    /// Backward-compatible alias for [`Self::apply_toml_str`].
    pub fn apply_toml_subset(&mut self, src: &str) {
        self.apply_toml_str(src);
    }

    /// Applies a JSON `/tune` patch using the same canonical schema and clamping bounds as TOML.
    /// Returns the list of keys that were accepted and applied.
    pub fn apply_tune_json(&mut self, patch: &Map<String, Value>) -> Vec<String> {
        let mut applied = Vec::new();
        for (k, v) in patch {
            if self.apply_field(k.as_str(), ConfigVal::Json(v)) {
                applied.push(k.clone());
            }
        }
        applied
    }

    /// Serializes the `/tune` projection matching `GET /tune`.
    pub fn to_tune_json(&self) -> Value {
        let m = self.mpc_cfg;
        let l = self.locomotion;
        let a = self.abilities;
        let d = self.director_cfg;
        let hack_str = match d.hack_mode {
            HackMode::AutoCipherWithFallback => "auto",
            HackMode::CipherOnly => "cipher",
            HackMode::ManualSolverOnly => "manual",
        };
        serde_json::json!({
            "depth": m.depth,
            "step_dt": m.step_dt,
            "beam_width": m.beam_width,
            "tau_lag_s": m.tau_lag_s,
            "r_comfort": m.r_comfort,
            "w_clear": m.w_clear,
            "w_energy": m.w_energy,
            "w_switch": m.w_switch,
            "hysteresis_bonus": m.hysteresis_bonus,
            "allow_melee_slam": m.allow_melee_slam,
            "allow_operator": l.allow_operator,
            "allow_archwing": l.allow_archwing,
            "allow_kdrive": l.allow_kdrive,
            "frame_source": LocomotionPolicy::format_frame_source(l.frame_source),
            "allow_titania": l.frames.titania,
            "allow_wukong": l.frames.wukong,
            "allow_volt": l.frames.volt,
            "allow_gauss": l.frames.gauss,
            "allow_nova": l.frames.nova,
            "allow_zephyr": l.frames.zephyr,
            "allow_saryn": l.frames.saryn,
            "titania_energy_min": a.titania_energy_min,
            "titania_capsule_radius": a.titania_capsule_radius,
            "cloud_duration_s": a.cloud_duration_s,
            "cloud_energy_cost": a.cloud_energy_cost,
            "speed_duration_s": a.speed_duration_s,
            "target_rotations": d.target_rotations,
            "hack_mode": hack_str,
            "bounty_tier": d.bounty_tier,
            "auto_accept_hub_bounty": d.auto_accept_hub_bounty,
            "bounty_repeat": d.bounty_repeat,
            "auto_capabilities": self.auto_capabilities,
            "nav_mode": match self.nav_mode {
                NavigationMode::HudWaypointLocal3D => "hud_waypoint_local_3d",
            },
        })
    }

    /// Atomically writes `LocomotionPolicy` flat keys into `path` (temp file + rename),
    /// preserving all unrelated keys, comments, and blank lines.
    pub fn save_locomotion_atomic(&self, path: &Path) -> io::Result<()> {
        let p = &self.locomotion;
        let entries: [(&str, String); 11] = [
            ("allow_operator", p.allow_operator.to_string()),
            ("allow_archwing", p.allow_archwing.to_string()),
            ("allow_kdrive", p.allow_kdrive.to_string()),
            (
                "frame_source",
                format!("\"{}\"", LocomotionPolicy::format_frame_source(p.frame_source)),
            ),
            ("allow_titania", p.frames.titania.to_string()),
            ("allow_wukong", p.frames.wukong.to_string()),
            ("allow_nova", p.frames.nova.to_string()),
            ("allow_volt", p.frames.volt.to_string()),
            ("allow_gauss", p.frames.gauss.to_string()),
            ("allow_zephyr", p.frames.zephyr.to_string()),
            ("allow_saryn", p.frames.saryn.to_string()),
        ];

        let existing = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };

        let mut written = [false; 11];
        let mut out_lines: Vec<String> = Vec::new();
        for raw in existing.lines() {
            let code = raw.split('#').next().unwrap_or("").trim();
            if let Some((k, _)) = code.split_once('=') {
                let key = k.trim();
                if let Some(idx) = entries.iter().position(|(ek, _)| *ek == key) {
                    if !written[idx] {
                        out_lines.push(format!("{} = {}", entries[idx].0, entries[idx].1));
                        written[idx] = true;
                    }
                    continue;
                }
            }
            out_lines.push(raw.to_owned());
        }
        for (idx, (k, v)) in entries.iter().enumerate() {
            if !written[idx] {
                out_lines.push(format!("{k} = {v}"));
            }
        }
        let mut content = out_lines.join("\n");
        content.push('\n');

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let seq = TOML_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("tas.toml");
        let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));
        std::fs::write(&tmp_path, content)?;
        if let Err(e) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e);
        }
        Ok(())
    }

    fn sync_locomotion_to_mpc(&mut self) {
        self.mpc_cfg.allow_operator = self.locomotion.allow_operator;
        self.mpc_cfg.allow_titania = self.locomotion.frames.titania;
        self.mpc_cfg.allow_wukong = self.locomotion.frames.wukong;
        self.mpc_cfg.allow_nova = self.locomotion.frames.nova;
        self.mpc_cfg.allow_volt = self.locomotion.frames.volt;
        self.mpc_cfg.allow_gauss = self.locomotion.frames.gauss;
        self.mpc_cfg.allow_zephyr = self.locomotion.frames.zephyr;
    }

    fn apply_field(&mut self, key: &str, val: ConfigVal<'_>) -> bool {
        match key {
            // MPC tuning
            "depth" => {
                let Some(n) = val.as_usize() else { return false };
                self.mpc_cfg.depth = n.clamp(1, 4);
            }
            "step_dt" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.step_dt = x.clamp(0.15, 1.0);
            }
            "beam_width" => {
                let Some(n) = val.as_usize() else { return false };
                self.mpc_cfg.beam_width = n.clamp(4, 32);
            }
            "tau_lag_s" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.tau_lag_s = x.clamp(0.0, 0.12);
            }
            "r_comfort" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.r_comfort = x.clamp(0.25, 1.5);
            }
            "w_clear" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.w_clear = x.clamp(0.0, 5.0);
            }
            "w_energy" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.w_energy = x.clamp(0.0, 1.0);
            }
            "w_switch" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.w_switch = x.clamp(0.0, 2.0);
            }
            "hysteresis_bonus" => {
                let Some(x) = val.as_f32() else { return false };
                self.mpc_cfg.hysteresis_bonus = x.clamp(0.0, 1.0);
            }
            "allow_melee_slam" => {
                let Some(b) = val.as_bool() else { return false };
                self.mpc_cfg.allow_melee_slam = b;
            }

            // Locomotion policy (single source of truth; synced to mpc_cfg)
            "allow_operator" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.allow_operator = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_archwing" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.allow_archwing = b;
            }
            "allow_kdrive" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.allow_kdrive = b;
            }
            "frame_source" => {
                let Some(mode) = val.as_str().and_then(LocomotionPolicy::parse_frame_source) else {
                    return false;
                };
                self.locomotion.frame_source = mode;
            }
            "allow_titania" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.titania = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_wukong" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.wukong = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_nova" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.nova = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_volt" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.volt = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_gauss" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.gauss = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_zephyr" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.zephyr = b;
                self.sync_locomotion_to_mpc();
            }
            "allow_saryn" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.saryn = b;
            }

            // Ability build parameters
            "titania_energy_min" => {
                let Some(x) = val.as_f32() else { return false };
                self.abilities.titania_energy_min = x.clamp(0.0, 300.0);
            }
            "titania_capsule_radius" => {
                let Some(x) = val.as_f32() else { return false };
                self.abilities.titania_capsule_radius = x.clamp(0.15, 0.6);
            }
            "cloud_duration_s" => {
                let Some(x) = val.as_f32() else { return false };
                self.abilities.cloud_duration_s = x.clamp(0.5, 15.0);
            }
            "cloud_energy_cost" => {
                let Some(x) = val.as_f32() else { return false };
                self.abilities.cloud_energy_cost = x.clamp(1.0, 100.0);
            }
            "speed_duration_s" => {
                let Some(x) = val.as_f32() else { return false };
                self.abilities.speed_duration_s = x.clamp(1.0, 60.0);
            }

            // MissionDirector config
            "target_rotations" => {
                let Some(n) = val.as_u64_lenient() else { return false };
                self.director_cfg.target_rotations = (n.min(u32::MAX as u64) as u32).clamp(1, 20);
            }
            "hack_mode" => {
                let Some(hm) = val.as_str().and_then(parse_hack_mode) else { return false };
                self.director_cfg.hack_mode = hm;
            }
            "bounty_tier" => {
                let Some(n) = val.as_u64_lenient() else { return false };
                self.director_cfg.bounty_tier = (n.min(u8::MAX as u64) as u8).clamp(1, 5);
            }
            "auto_accept_hub_bounty" => {
                let Some(b) = val.as_bool() else { return false };
                self.director_cfg.auto_accept_hub_bounty = b;
            }
            "bounty_repeat" | "repeat_bounties" => {
                let Some(b) = val.as_bool() else { return false };
                self.director_cfg.bounty_repeat = b;
            }

            // Runtime, navigation & keybinds
            "toggle_autopilot" | "hotkey" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.hotkey = vk;
            }
            "profile" => {
                let Some(p) = val.as_str().and_then(parse_profile) else { return false };
                self.profile = p;
            }
            "use_indoor_navmesh" => {
                let Some(b) = val.as_bool() else { return false };
                self.use_indoor_navmesh = b;
            }
            "combat_on" => {
                let Some(b) = val.as_bool() else { return false };
                self.combat_on = b;
            }
            "auto_aim" => {
                let Some(b) = val.as_bool() else { return false };
                self.auto_aim = b;
            }
            "autofire" => {
                let Some(b) = val.as_bool() else { return false };
                self.autofire = b;
            }
            "record_replay" => {
                let Some(b) = val.as_bool() else { return false };
                self.record_replay = b;
            }
            "director_enabled" => {
                let Some(b) = val.as_bool() else { return false };
                self.director_enabled = b;
            }
            "auto_capabilities" => {
                let Some(b) = val.as_bool() else { return false };
                self.auto_capabilities = b;
            }
            "nav_mode" => {
                let Some(nm) = val.as_str().and_then(parse_nav_mode) else { return false };
                self.nav_mode = nm;
            }

            _ => return false,
        }
        true
    }
}

impl Default for UnifiedTasConfig {
    fn default() -> Self {
        Self::default_const()
    }
}

enum ConfigVal<'a> {
    Toml(&'a str),
    Json(&'a Value),
}

impl<'a> ConfigVal<'a> {
    fn as_bool(&self) -> Option<bool> {
        match self {
            ConfigVal::Toml(s) => match s.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => Some(true),
                "false" | "0" | "no" => Some(false),
                _ => None,
            },
            ConfigVal::Json(v) => v.as_bool(),
        }
    }

    fn as_f32(&self) -> Option<f32> {
        match self {
            ConfigVal::Toml(s) => s.parse::<f32>().ok().filter(|x| x.is_finite()),
            ConfigVal::Json(v) => v.as_f64().map(|x| x as f32).filter(|x| x.is_finite()),
        }
    }

    fn as_usize(&self) -> Option<usize> {
        match self {
            ConfigVal::Toml(s) => s.parse::<usize>().ok(),
            ConfigVal::Json(v) => v.as_u64().map(|x| x as usize),
        }
    }

    fn as_u64_lenient(&self) -> Option<u64> {
        match self {
            ConfigVal::Toml(s) => s.parse::<u64>().ok(),
            ConfigVal::Json(v) => v
                .as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok())),
        }
    }

    fn as_str(&self) -> Option<&'a str> {
        match self {
            ConfigVal::Toml(s) => Some(*s),
            ConfigVal::Json(v) => v.as_str(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wf_proto::{FrameKind, FrameSourceMode};

    fn json_map(v: Value) -> Map<String, Value> {
        v.as_object().expect("expected JSON object").clone()
    }

    #[test]
    fn toml_and_tune_json_produce_identical_state_and_sync_locomotion() {
        let mut from_toml = UnifiedTasConfig::default();
        from_toml.apply_toml_str(
            r#"
            # full parity test
            depth = 4
            step_dt = 0.42
            beam_width = 16
            tau_lag_s = 0.05
            r_comfort = 0.9
            w_clear = 2.5
            w_energy = 0.4
            w_switch = 1.2
            hysteresis_bonus = 0.35
            allow_melee_slam = true
            allow_operator = true
            allow_archwing = false
            allow_kdrive = false
            frame_source = "titania"
            allow_titania = false
            allow_wukong = false
            allow_nova = false
            allow_volt = false
            allow_gauss = false
            allow_zephyr = false
            allow_saryn = false
            titania_energy_min = 75.0
            titania_capsule_radius = 0.32
            cloud_duration_s = 4.5
            cloud_energy_cost = 25.0
            speed_duration_s = 12.0
            target_rotations = 4
            hack_mode = "manual"
            bounty_tier = 3
            auto_accept_hub_bounty = false
            bounty_repeat = false
            auto_capabilities = false
            nav_mode = "hud_waypoint_local_3d"
            "#,
        );

        let mut from_json = UnifiedTasConfig::default();
        let patch = json_map(serde_json::json!({
            "depth": 4,
            "step_dt": 0.42,
            "beam_width": 16,
            "tau_lag_s": 0.05,
            "r_comfort": 0.9,
            "w_clear": 2.5,
            "w_energy": 0.4,
            "w_switch": 1.2,
            "hysteresis_bonus": 0.35,
            "allow_melee_slam": true,
            "allow_operator": true,
            "allow_archwing": false,
            "allow_kdrive": false,
            "frame_source": "titania",
            "allow_titania": false,
            "allow_wukong": false,
            "allow_nova": false,
            "allow_volt": false,
            "allow_gauss": false,
            "allow_zephyr": false,
            "allow_saryn": false,
            "titania_energy_min": 75.0,
            "titania_capsule_radius": 0.32,
            "cloud_duration_s": 4.5,
            "cloud_energy_cost": 25.0,
            "speed_duration_s": 12.0,
            "target_rotations": 4,
            "hack_mode": "manual",
            "bounty_tier": 3,
            "auto_accept_hub_bounty": false,
            "bounty_repeat": false,
            "auto_capabilities": false,
            "nav_mode": "hud_waypoint_local_3d",
        }));
        let applied = from_json.apply_tune_json(&patch);
        assert_eq!(applied.len(), 33);

        // Exact JSON projection parity across all 33 /tune keys.
        assert_eq!(from_toml.to_tune_json(), from_json.to_tune_json());

        // Locomotion policy and mpc_cfg mirrors stay synchronized without caller dual-writes.
        for cfg in [&from_toml, &from_json] {
            assert!(cfg.locomotion.allow_operator);
            assert!(cfg.mpc_cfg.allow_operator);
            assert_eq!(cfg.locomotion.frame_source, FrameSourceMode::Manual(FrameKind::Titania));
            assert!(!cfg.locomotion.frames.titania && !cfg.mpc_cfg.allow_titania);
            assert!(!cfg.locomotion.frames.wukong && !cfg.mpc_cfg.allow_wukong);
            assert!(!cfg.locomotion.frames.nova && !cfg.mpc_cfg.allow_nova);
            assert!(!cfg.locomotion.frames.volt && !cfg.mpc_cfg.allow_volt);
            assert!(!cfg.locomotion.frames.gauss && !cfg.mpc_cfg.allow_gauss);
            assert!(!cfg.locomotion.frames.zephyr && !cfg.mpc_cfg.allow_zephyr);
            assert!(!cfg.locomotion.frames.saryn);
        }
    }

    #[test]
    fn clamping_bounds_are_identical_between_toml_and_json() {
        let mut lo_toml = UnifiedTasConfig::default();
        lo_toml.apply_toml_str(
            r#"
            depth = 0
            step_dt = -5.0
            beam_width = 1
            tau_lag_s = -1.0
            r_comfort = 0.01
            w_clear = -2.0
            w_energy = -0.5
            w_switch = -1.0
            hysteresis_bonus = -0.2
            titania_energy_min = -10.0
            titania_capsule_radius = 0.01
            cloud_duration_s = 0.0
            cloud_energy_cost = 0.0
            speed_duration_s = 0.0
            target_rotations = 0
            bounty_tier = 0
            "#,
        );

        let mut lo_json = UnifiedTasConfig::default();
        lo_json.apply_tune_json(&json_map(serde_json::json!({
            "depth": 0,
            "step_dt": -5.0,
            "beam_width": 1,
            "tau_lag_s": -1.0,
            "r_comfort": 0.01,
            "w_clear": -2.0,
            "w_energy": -0.5,
            "w_switch": -1.0,
            "hysteresis_bonus": -0.2,
            "titania_energy_min": -10.0,
            "titania_capsule_radius": 0.01,
            "cloud_duration_s": 0.0,
            "cloud_energy_cost": 0.0,
            "speed_duration_s": 0.0,
            "target_rotations": 0,
            "bounty_tier": 0,
        })));

        assert_eq!(lo_toml.to_tune_json(), lo_json.to_tune_json());
        assert_eq!(lo_toml.mpc_cfg.depth, 1);
        assert!((lo_toml.mpc_cfg.step_dt - 0.15).abs() < 1e-6);
        assert_eq!(lo_toml.mpc_cfg.beam_width, 4);
        assert!((lo_toml.mpc_cfg.tau_lag_s - 0.0).abs() < 1e-6);
        assert!((lo_toml.mpc_cfg.r_comfort - 0.25).abs() < 1e-6);
        assert!((lo_toml.mpc_cfg.w_clear - 0.0).abs() < 1e-6);
        assert!((lo_toml.mpc_cfg.w_energy - 0.0).abs() < 1e-6);
        assert!((lo_toml.mpc_cfg.w_switch - 0.0).abs() < 1e-6);
        assert!((lo_toml.mpc_cfg.hysteresis_bonus - 0.0).abs() < 1e-6);
        assert!((lo_toml.abilities.titania_energy_min - 0.0).abs() < 1e-6);
        assert!((lo_toml.abilities.titania_capsule_radius - 0.15).abs() < 1e-6);
        assert!((lo_toml.abilities.cloud_duration_s - 0.5).abs() < 1e-6);
        assert!((lo_toml.abilities.cloud_energy_cost - 1.0).abs() < 1e-6);
        assert!((lo_toml.abilities.speed_duration_s - 1.0).abs() < 1e-6);
        assert_eq!(lo_toml.director_cfg.target_rotations, 1);
        assert_eq!(lo_toml.director_cfg.bounty_tier, 1);

        let mut hi_toml = UnifiedTasConfig::default();
        hi_toml.apply_toml_str(
            r#"
            depth = 99
            step_dt = 9.0
            beam_width = 999
            tau_lag_s = 1.0
            r_comfort = 9.0
            w_clear = 99.0
            w_energy = 9.0
            w_switch = 9.0
            hysteresis_bonus = 9.0
            titania_energy_min = 999.0
            titania_capsule_radius = 9.0
            cloud_duration_s = 99.0
            cloud_energy_cost = 999.0
            speed_duration_s = 999.0
            target_rotations = 999
            bounty_tier = 999
            "#,
        );

        let mut hi_json = UnifiedTasConfig::default();
        hi_json.apply_tune_json(&json_map(serde_json::json!({
            "depth": 99,
            "step_dt": 9.0,
            "beam_width": 999,
            "tau_lag_s": 1.0,
            "r_comfort": 9.0,
            "w_clear": 99.0,
            "w_energy": 9.0,
            "w_switch": 9.0,
            "hysteresis_bonus": 9.0,
            "titania_energy_min": 999.0,
            "titania_capsule_radius": 9.0,
            "cloud_duration_s": 99.0,
            "cloud_energy_cost": 999.0,
            "speed_duration_s": 999.0,
            "target_rotations": "999",
            "bounty_tier": "999",
        })));

        assert_eq!(hi_toml.to_tune_json(), hi_json.to_tune_json());
        assert_eq!(hi_toml.mpc_cfg.depth, 4);
        assert!((hi_toml.mpc_cfg.step_dt - 1.0).abs() < 1e-6);
        assert_eq!(hi_toml.mpc_cfg.beam_width, 32);
        assert!((hi_toml.mpc_cfg.tau_lag_s - 0.12).abs() < 1e-6);
        assert!((hi_toml.mpc_cfg.r_comfort - 1.5).abs() < 1e-6);
        assert!((hi_toml.mpc_cfg.w_clear - 5.0).abs() < 1e-6);
        assert!((hi_toml.mpc_cfg.w_energy - 1.0).abs() < 1e-6);
        assert!((hi_toml.mpc_cfg.w_switch - 2.0).abs() < 1e-6);
        assert!((hi_toml.mpc_cfg.hysteresis_bonus - 1.0).abs() < 1e-6);
        assert!((hi_toml.abilities.titania_energy_min - 300.0).abs() < 1e-6);
        assert!((hi_toml.abilities.titania_capsule_radius - 0.6).abs() < 1e-6);
        assert!((hi_toml.abilities.cloud_duration_s - 15.0).abs() < 1e-6);
        assert!((hi_toml.abilities.cloud_energy_cost - 100.0).abs() < 1e-6);
        assert!((hi_toml.abilities.speed_duration_s - 60.0).abs() < 1e-6);
        assert_eq!(hi_toml.director_cfg.target_rotations, 20);
        assert_eq!(hi_toml.director_cfg.bounty_tier, 5);
    }

    #[test]
    fn invalid_and_unknown_inputs_are_rejected_without_corrupting_state() {
        let mut cfg = UnifiedTasConfig::default();
        let before = cfg.to_tune_json();

        cfg.apply_toml_str(
            r#"
            step_dt = NaN
            r_comfort = inf
            hack_mode = "bogus"
            frame_source = "not_a_frame"
            unknown_key = "ignored"
            "#,
        );
        assert_eq!(cfg.to_tune_json(), before);

        let applied = cfg.apply_tune_json(&json_map(serde_json::json!({
            "depth": "bad",
            "allow_operator": 123,
            "frame_source": "not_a_frame",
            "hack_mode": "bogus",
            "unknown_key": true,
        })));
        assert!(applied.is_empty());
        assert_eq!(cfg.to_tune_json(), before);
    }

    #[test]
    fn toml_runtime_and_keybind_aliases_work() {
        let mut cfg = UnifiedTasConfig::default();
        cfg.apply_toml_str(
            r#"
            toggle_autopilot = "F8"
            profile = "TitaniaFlight"
            use_indoor_navmesh = false
            combat_on = false
            auto_aim = false
            autofire = false
            record_replay = false
            director_enabled = false
            repeat_bounties = false
            "#,
        );
        assert_eq!(cfg.hotkey, 0x77);
        assert_eq!(cfg.profile, MovementProfile::TitaniaFlight);
        assert!(!cfg.use_indoor_navmesh);
        assert!(!cfg.combat_on);
        assert!(!cfg.auto_aim);
        assert!(!cfg.autofire);
        assert!(!cfg.record_replay);
        assert!(!cfg.director_enabled);
        assert!(!cfg.director_cfg.bounty_repeat);
    }

    #[test]
    fn save_locomotion_atomic_preserves_unrelated_keys_and_roundtrips() {
        let dir = std::env::temp_dir().join(format!(
            "warframe_tas_unified_cfg_{}",
            std::process::id()
        ));
        let path = dir.join("nested").join("tas.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "# user header\ntoggle_autopilot = \"F8\"\nhack_mode = \"manual\"\n\nallow_operator = true\nallow_operator = true\ncombat_on = false\n",
        )
        .unwrap();

        let mut cfg = UnifiedTasConfig::default();
        let applied = cfg.apply_tune_json(&json_map(serde_json::json!({
            "allow_operator": false,
            "allow_archwing": false,
            "allow_kdrive": true,
            "frame_source": "wukong",
            "allow_titania": false,
            "allow_zephyr": false,
            "allow_saryn": false,
        })));
        assert!(applied.iter().all(|k| UnifiedTasConfig::is_locomotion_key(k)));

        cfg.save_locomotion_atomic(&path).expect("atomic save succeeds");

        // No leftover temp files in directory.
        let leftover_tmps: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftover_tmps.is_empty(), "temp files must be cleaned up");

        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# user header"));
        assert!(saved.contains("toggle_autopilot = \"F8\""));
        assert!(saved.contains("hack_mode = \"manual\""));
        assert!(saved.contains("combat_on = false"));
        assert_eq!(
            saved.lines().filter(|l| l.starts_with("allow_operator =")).count(),
            1,
            "duplicate locomotion keys must be deduplicated"
        );

        let mut reloaded = UnifiedTasConfig::default();
        reloaded.apply_toml_str(&saved);
        assert_eq!(reloaded.hotkey, 0x77);
        assert_eq!(reloaded.director_cfg.hack_mode, HackMode::ManualSolverOnly);
        assert!(!reloaded.combat_on);
        assert_eq!(reloaded.locomotion, cfg.locomotion);
        assert!(!reloaded.mpc_cfg.allow_operator);
        assert!(!reloaded.mpc_cfg.allow_titania);
        assert!(!reloaded.mpc_cfg.allow_zephyr);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

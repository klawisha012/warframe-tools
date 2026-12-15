//! Unified TAS configuration schema, TOML subset parsing, HTTP `/tune` JSON
//! projection/patching, clamping rules, and atomic `config/tas.toml` persistence.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};
use wf_autopilot::abilities::AbilityBuildParams;
use wf_autopilot::director::DirectorConfig;
use wf_autopilot::{AbCurvesConfig, FireMode, LoadoutPolicy, MovementProfile, WeaponSpec};
use wf_proto::{HackMode, LocomotionPolicy};

use crate::tas::engine::{default_director_cfg, parse_hack_mode, parse_profile, parse_vk_code};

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
    pub combat_hotkey: u32,
    pub auto_aim_hotkey: Option<u32>,
    pub autofire_hotkey: Option<u32>,
    pub abilities_hotkey: Option<u32>,
    pub esp_hotkey: Option<u32>,
    pub cancel_hotkey: Option<u32>,
    pub shutdown_hotkey: Option<u32>,
    pub overlay_hotkey: Option<u32>,
    pub profile: MovementProfile,
    pub abilities: AbilityBuildParams,
    pub locomotion: LocomotionPolicy,
    pub combat_on: bool,
    pub auto_aim: bool,
    pub weakpoint_only: bool,
    pub visible_only: bool,
    pub aim_smoothness: f32,
    pub aim_fov_deg: f32,
    pub combat_range_m: f32,
    pub auto_incarnon: bool,
    pub auto_ads: bool,
    pub autofire: bool,
    pub abcurves: AbCurvesConfig,
    pub loadout: LoadoutPolicy,
    pub record_replay: bool,
    pub director_enabled: bool,
    pub director_cfg: DirectorConfig,
    pub auto_capabilities: bool,
}

impl UnifiedTasConfig {
    pub const fn default_const() -> Self {
        Self {
            on: false,
            hotkey: 0x77, // F8
            combat_hotkey: 0x76, // F7
            auto_aim_hotkey: None,
            autofire_hotkey: None,
            abilities_hotkey: None,
            esp_hotkey: None,
            cancel_hotkey: None,
            shutdown_hotkey: Some(0x23), // End
            overlay_hotkey: Some(0x2D),  // Insert
            profile: MovementProfile::UniversalParkour,
            abilities: AbilityBuildParams::default_const(),
            locomotion: LocomotionPolicy::default_const(),
            combat_on: true,
            auto_aim: true,
            weakpoint_only: false,
            visible_only: true,
            aim_smoothness: 0.25,
            aim_fov_deg: 100.0,
            combat_range_m: 45.0,
            auto_incarnon: true,
            auto_ads: false,
            autofire: true,
            abcurves: AbCurvesConfig::default_const(),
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
        let l = self.locomotion;
        let a = self.abilities;
        let d = self.director_cfg;
        let hack_str = match d.hack_mode {
            HackMode::AutoCipherWithFallback => "auto",
            HackMode::CipherOnly => "cipher",
            HackMode::ManualSolverOnly => "manual",
        };
        serde_json::json!({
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
            "endless_vote_mode": d.endless_vote_mode.as_str(),
            "endless_min_waves": d.endless_min_waves,
            "auto_capabilities": self.auto_capabilities,
        })
    }

    /// Returns the 11 `LocomotionPolicy` TOML key-value pairs.
    pub fn locomotion_entries(&self) -> [(&'static str, String); 11] {
        let p = &self.locomotion;
        [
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
        ]
    }

    /// Returns all persisted runtime, combat, loadout, tune, locomotion, and optional ESP entries.
    pub fn full_persisted_entries(
        &self,
        esp: Option<&wf_proto::EspConfigDto>,
    ) -> Vec<(&'static str, String)> {
        let hack_str = match self.director_cfg.hack_mode {
            HackMode::AutoCipherWithFallback => "auto",
            HackMode::CipherOnly => "cipher",
            HackMode::ManualSolverOnly => "manual",
        };
        let mut out: Vec<(&'static str, String)> = self.locomotion_entries().into_iter().collect();
        out.extend([
            ("titania_energy_min", self.abilities.titania_energy_min.to_string()),
            ("titania_capsule_radius", self.abilities.titania_capsule_radius.to_string()),
            ("cloud_duration_s", self.abilities.cloud_duration_s.to_string()),
            ("cloud_energy_cost", self.abilities.cloud_energy_cost.to_string()),
            ("speed_duration_s", self.abilities.speed_duration_s.to_string()),
            ("target_rotations", self.director_cfg.target_rotations.to_string()),
            ("hack_mode", format!("\"{hack_str}\"")),
            ("bounty_tier", self.director_cfg.bounty_tier.to_string()),
            ("auto_accept_hub_bounty", self.director_cfg.auto_accept_hub_bounty.to_string()),
            ("bounty_repeat", self.director_cfg.bounty_repeat.to_string()),
            ("endless_vote_mode", format!("\"{}\"", self.director_cfg.endless_vote_mode.as_str())),
            ("endless_min_waves", self.director_cfg.endless_min_waves.to_string()),
            ("director_enabled", self.director_enabled.to_string()),
            ("auto_capabilities", self.auto_capabilities.to_string()),
            ("profile", format!("\"{}\"", crate::tas::engine::profile_label(self.profile))),
            ("combat_on", self.combat_on.to_string()),
            ("auto_aim", self.auto_aim.to_string()),
            ("weakpoint_only", self.weakpoint_only.to_string()),
            ("visible_only", self.visible_only.to_string()),
            ("aim_smoothness", self.aim_smoothness.to_string()),
            ("aim_fov_deg", self.aim_fov_deg.to_string()),
            ("combat_range_m", self.combat_range_m.to_string()),
            ("auto_incarnon", self.auto_incarnon.to_string()),
            ("auto_ads", self.auto_ads.to_string()),
            ("autofire", self.autofire.to_string()),
            ("abcurves_aim", self.abcurves.enabled.to_string()),
            ("abcurves_renderer", self.abcurves.renderer.to_string()),
            ("abcurves_human_start", self.abcurves.human_start.to_string()),
            ("abcurves_time_scale", self.abcurves.time_scale.to_string()),
            ("abcurves_rad_per_count", self.abcurves.rad_per_count.to_string()),
            ("abcurves_seed", self.abcurves.seed.to_string()),
            ("abcurves_renderer_seed", self.abcurves.renderer_seed.to_string()),
            ("abcurves_reanchor_ms", self.abcurves.reanchor_ms.to_string()),
            ("allow_primary", self.loadout.allow_primary.to_string()),
            ("allow_secondary", self.loadout.allow_secondary.to_string()),
            ("allow_melee", self.loadout.allow_melee.to_string()),
            ("record_replay", self.record_replay.to_string()),
        ]);
        if let Some(e) = esp {
            out.extend([
                ("esp_enabled", e.enabled.to_string()),
                ("esp_max_dist_m", e.max_dist_m.to_string()),
                ("esp_categories", format!("\"{}\"", e.categories.join(","))),
                ("esp_exact", format!("\"{}\"", e.exact.join(","))),
            ]);
        }
        out
    }

    /// Atomically writes `LocomotionPolicy` flat keys into `path` (temp file + rename),
    /// preserving all unrelated keys, comments, and blank lines.
    pub fn save_locomotion_atomic(&self, path: &Path) -> io::Result<()> {
        save_toml_entries_atomic(path, &self.locomotion_entries())
    }

    /// Atomically writes all persisted settings (plus optional ESP state) into `path`,
    /// preserving unrelated keys (such as keybinds), comments, and blank lines.
    pub fn save_all_atomic(
        &self,
        path: &Path,
        esp: Option<&wf_proto::EspConfigDto>,
    ) -> io::Result<()> {
        save_toml_entries_atomic(path, &self.full_persisted_entries(esp))
    }

    /// Syncs all global hotkey virtual-key codes from `KeybindsConfig`.
    pub fn apply_keybinds(&mut self, kb: &wf_proto::KeybindsConfig) {
        let opt_vk = |s: &Option<String>| {
            s.as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .and_then(parse_vk_code)
        };
        self.hotkey = if kb.toggle_autopilot.trim().is_empty() {
            0
        } else {
            parse_vk_code(&kb.toggle_autopilot).unwrap_or(0)
        };
        self.combat_hotkey = opt_vk(&kb.toggle_combat).unwrap_or(0);
        self.auto_aim_hotkey = opt_vk(&kb.toggle_auto_aim);
        self.autofire_hotkey = opt_vk(&kb.toggle_autofire);
        self.abilities_hotkey = opt_vk(&kb.toggle_abilities);
        self.esp_hotkey = opt_vk(&kb.toggle_esp);
        self.cancel_hotkey = opt_vk(&kb.cancel_hotkey);
        self.shutdown_hotkey = opt_vk(&kb.shutdown_hotkey);
        self.overlay_hotkey = opt_vk(&kb.toggle_overlay);
    }

    /// Atomically persists only the keys listed in `keys` from the current config state.
    pub fn save_selected_keys_atomic(&self, path: &Path, keys: &[String]) -> io::Result<()> {
        let all = self.full_persisted_entries(None);
        let selected: Vec<(&str, String)> = all
            .into_iter()
            .filter(|(k, _)| keys.iter().any(|wanted| wanted == k))
            .collect();
        if selected.is_empty() {
            return Ok(());
        }
        save_toml_entries_atomic(path, &selected)
    }

    fn apply_field(&mut self, key: &str, val: ConfigVal<'_>) -> bool {
        match key {
            // Locomotion policy (single source of truth)
            "allow_operator" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.allow_operator = b;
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
            }
            "allow_wukong" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.wukong = b;
            }
            "allow_nova" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.nova = b;
            }
            "allow_volt" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.volt = b;
            }
            "allow_gauss" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.gauss = b;
            }
            "allow_zephyr" => {
                let Some(b) = val.as_bool() else { return false };
                self.locomotion.frames.zephyr = b;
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
            "endless_vote_mode" => {
                let Some(m) = val.as_str().and_then(wf_proto::EndlessVoteMode::parse) else {
                    return false;
                };
                self.director_cfg.endless_vote_mode = m;
            }
            "endless_min_waves" => {
                let Some(n) = val.as_u64_lenient() else { return false };
                self.director_cfg.endless_min_waves = (n.min(u32::MAX as u64) as u32).clamp(1, 200);
            }

            // Runtime & keybinds
            "toggle_autopilot" | "hotkey" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.hotkey = vk;
            }
            "toggle_combat" | "combat_hotkey" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.combat_hotkey = vk;
            }
            "toggle_auto_aim" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.auto_aim_hotkey = Some(vk);
            }
            "toggle_autofire" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.autofire_hotkey = Some(vk);
            }
            "toggle_abilities" | "abilities_hotkey" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.abilities_hotkey = Some(vk);
            }
            "toggle_esp" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.esp_hotkey = Some(vk);
            }
            "cancel_hotkey" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.cancel_hotkey = Some(vk);
            }
            "shutdown_hotkey" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.shutdown_hotkey = Some(vk);
            }
            "toggle_overlay" => {
                let Some(vk) = val.as_str().and_then(parse_vk_code) else { return false };
                self.overlay_hotkey = Some(vk);
            }
            "profile" => {
                let Some(p) = val.as_str().and_then(parse_profile) else { return false };
                self.profile = p;
            }
            "combat_on" => {
                let Some(b) = val.as_bool() else { return false };
                self.combat_on = b;
            }
            "auto_aim" => {
                let Some(b) = val.as_bool() else { return false };
                self.auto_aim = b;
            }
            "weakpoint_only" => {
                let Some(b) = val.as_bool() else { return false };
                self.weakpoint_only = b;
            }
            "visible_only" => {
                let Some(b) = val.as_bool() else { return false };
                self.visible_only = b;
            }
            "aim_smoothness" => {
                let Some(f) = val.as_f32() else { return false };
                self.aim_smoothness = f.clamp(0.0, 1.0);
            }
            "aim_fov_deg" => {
                let Some(f) = val.as_f32() else { return false };
                self.aim_fov_deg = f.clamp(0.0, 360.0);
            }
            "combat_range_m" => {
                let Some(f) = val.as_f32() else { return false };
                let r = f.clamp(0.0, 500.0);
                self.combat_range_m = r;
                self.loadout.primary.range_m = r;
                self.loadout.secondary.range_m = r;
            }
            "auto_incarnon" => {
                let Some(b) = val.as_bool() else { return false };
                self.auto_incarnon = b;
            }
            "auto_ads" => {
                let Some(b) = val.as_bool() else { return false };
                self.auto_ads = b;
            }
            "autofire" => {
                let Some(b) = val.as_bool() else { return false };
                self.autofire = b;
            }
            "abcurves_aim" => {
                let Some(b) = val.as_bool() else { return false };
                self.abcurves.enabled = b;
            }
            "abcurves_renderer" => {
                let Some(b) = val.as_bool() else { return false };
                self.abcurves.renderer = b;
            }
            "abcurves_human_start" => {
                let Some(b) = val.as_bool() else { return false };
                self.abcurves.human_start = b;
            }
            "abcurves_time_scale" => {
                let Some(f) = val.as_f32() else { return false };
                self.abcurves.time_scale = f.clamp(0.25, 3.0);
            }
            "abcurves_rad_per_count" => {
                let Some(f) = val.as_f32() else { return false };
                self.abcurves.rad_per_count = if f > 0.0 { f.clamp(0.00005, 0.02) } else { 0.0 };
            }
            "abcurves_seed" => {
                let Some(n) = val.as_u64_lenient() else { return false };
                self.abcurves.seed = n;
            }
            "abcurves_renderer_seed" => {
                let Some(n) = val.as_u64_lenient() else { return false };
                self.abcurves.renderer_seed = n;
            }
            "abcurves_reanchor_ms" => {
                let Some(n) = val.as_u64_lenient() else { return false };
                self.abcurves.reanchor_ms = (n.min(u32::MAX as u64) as u32).clamp(50, 2000);
            }
            "allow_primary" => {
                let Some(b) = val.as_bool() else { return false };
                self.loadout.allow_primary = b;
            }
            "allow_secondary" => {
                let Some(b) = val.as_bool() else { return false };
                self.loadout.allow_secondary = b;
            }
            "allow_melee" => {
                let Some(b) = val.as_bool() else { return false };
                self.loadout.allow_melee = b;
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

/// Atomically upserts flat `key = value` entries into a TOML file, preserving unrelated keys and comments.
pub(crate) fn save_toml_entries_atomic(path: &Path, entries: &[(&str, String)]) -> io::Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };

    let mut written = vec![false; entries.len()];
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

/// Parses optional `esp_*` flat TOML keys into `esp` (`esp_categories` / `esp_exact` comma-separated).
pub fn parse_esp_toml_str(text: &str, esp: &mut wf_proto::EspConfigDto) {
    let split_list = |raw: &str| -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        raw.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && seen.insert((*s).to_owned()))
            .map(ToOwned::to_owned)
            .collect()
    };
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"').trim_matches('\'');
        match key {
            "esp_enabled" => {
                if let Some(b) = ConfigVal::Toml(val).as_bool() {
                    esp.enabled = b;
                }
            }
            "esp_max_dist_m" => {
                if let Some(d) = ConfigVal::Toml(val).as_f32() {
                    esp.max_dist_m = d.clamp(0.0, 5000.0);
                }
            }
            "esp_categories" => {
                esp.categories = split_list(val)
                    .into_iter()
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
            }
            "esp_exact" => {
                esp.exact = split_list(val);
            }
            _ => {}
        }
    }
}

/// Resolves optional `KeybindsConfig::toggle_abilities` into a virtual-key code
/// (polled via `GetAsyncKeyState` on Windows and `wf_mem::keys::vk_down` on Linux).
pub fn parse_toggle_abilities_hotkey(keybinds: &wf_proto::KeybindsConfig) -> Option<u32> {
    keybinds
        .toggle_abilities
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_vk_code)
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
    fn toml_and_tune_json_produce_identical_state() {
        let mut from_toml = UnifiedTasConfig::default();
        from_toml.apply_toml_str(
            r#"
            # full parity test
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
            "#,
        );

        let mut from_json = UnifiedTasConfig::default();
        let patch = json_map(serde_json::json!({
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
        }));
        let applied = from_json.apply_tune_json(&patch);
        assert_eq!(applied.len(), 22);
        assert_eq!(from_toml.to_tune_json(), from_json.to_tune_json());

        for cfg in [&from_toml, &from_json] {
            assert!(cfg.locomotion.allow_operator);
            assert_eq!(cfg.locomotion.frame_source, FrameSourceMode::Manual(FrameKind::Titania));
            assert!(!cfg.locomotion.frames.titania);
            assert!(!cfg.locomotion.frames.wukong);
            assert!(!cfg.locomotion.frames.nova);
            assert!(!cfg.locomotion.frames.volt);
            assert!(!cfg.locomotion.frames.gauss);
            assert!(!cfg.locomotion.frames.zephyr);
            assert!(!cfg.locomotion.frames.saryn);
        }
    }

    #[test]
    fn clamping_bounds_are_identical_between_toml_and_json() {
        let mut lo_toml = UnifiedTasConfig::default();
        lo_toml.apply_toml_str(
            r#"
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
            "titania_energy_min": -10.0,
            "titania_capsule_radius": 0.01,
            "cloud_duration_s": 0.0,
            "cloud_energy_cost": 0.0,
            "speed_duration_s": 0.0,
            "target_rotations": 0,
            "bounty_tier": 0,
        })));

        assert_eq!(lo_toml.to_tune_json(), lo_json.to_tune_json());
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
            "titania_energy_min": 999.0,
            "titania_capsule_radius": 9.0,
            "cloud_duration_s": 99.0,
            "cloud_energy_cost": 999.0,
            "speed_duration_s": 999.0,
            "target_rotations": "999",
            "bounty_tier": "999",
        })));

        assert_eq!(hi_toml.to_tune_json(), hi_json.to_tune_json());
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
            titania_energy_min = NaN
            cloud_duration_s = inf
            hack_mode = "bogus"
            frame_source = "not_a_frame"
            unknown_key = "ignored"
            "#,
        );
        assert_eq!(cfg.to_tune_json(), before);

        let applied = cfg.apply_tune_json(&json_map(serde_json::json!({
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

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn toggle_abilities_hotkey_parses_optional_keybinds_and_toml() {
        let mut cfg = UnifiedTasConfig::default();
        assert_eq!(cfg.abilities_hotkey, None);

        cfg.apply_toml_str("toggle_abilities = \"F9\"\n");
        assert_eq!(cfg.abilities_hotkey, Some(0x78));

        cfg.apply_toml_str("abilities_hotkey = \"g\"\n");
        assert_eq!(cfg.abilities_hotkey, Some(0x47));

        // Invalid key does not corrupt previously parsed hotkey.
        cfg.apply_toml_str("toggle_abilities = \"not_a_key\"\n");
        assert_eq!(cfg.abilities_hotkey, Some(0x47));

        let mut kb = wf_proto::KeybindsConfig::default();
        assert_eq!(parse_toggle_abilities_hotkey(&kb), None);

        kb.toggle_abilities = Some("F11".to_owned());
        assert_eq!(parse_toggle_abilities_hotkey(&kb), Some(0x7A));

        kb.toggle_abilities = Some("   ".to_owned());
        assert_eq!(parse_toggle_abilities_hotkey(&kb), None);
    }

    #[test]
    fn save_all_atomic_persists_all_runtime_combat_loadout_and_esp_settings() {
        let dir = std::env::temp_dir().join(format!(
            "warframe_tas_full_cfg_{}",
            std::process::id()
        ));
        let path = dir.join("tas.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "# keep header\ntoggle_autopilot = \"F8\"\n").unwrap();

        let mut cfg = UnifiedTasConfig::default();
        cfg.on = true;
        cfg.profile = MovementProfile::WukongCloud;
        cfg.combat_on = false;
        cfg.auto_aim = false;
        cfg.weakpoint_only = true;
        cfg.visible_only = false;
        cfg.aim_smoothness = 0.0;
        cfg.aim_fov_deg = 360.0;
        cfg.combat_range_m = 255.0;
        cfg.loadout.primary.range_m = 255.0;
        cfg.loadout.secondary.range_m = 255.0;
        cfg.auto_incarnon = false;
        cfg.auto_ads = true;
        cfg.autofire = false;
        cfg.abcurves = AbCurvesConfig {
            enabled: true,
            renderer: false,
            human_start: false,
            time_scale: 1.75,
            rad_per_count: 0.0012,
            seed: 9999,
            renderer_seed: 777,
            reanchor_ms: 420,
        };
        cfg.loadout.allow_primary = false;
        cfg.loadout.allow_secondary = true;
        cfg.loadout.allow_melee = true;
        cfg.record_replay = false;
        cfg.director_enabled = false;
        cfg.director_cfg.target_rotations = 5;
        cfg.director_cfg.hack_mode = HackMode::ManualSolverOnly;
        cfg.director_cfg.bounty_tier = 4;
        cfg.director_cfg.auto_accept_hub_bounty = false;
        cfg.director_cfg.bounty_repeat = false;
        cfg.director_cfg.endless_vote_mode = wf_proto::EndlessVoteMode::Extract;
        cfg.director_cfg.endless_min_waves = 15;
        cfg.abilities.titania_energy_min = 90.0;
        cfg.auto_capabilities = false;

        let esp = wf_proto::EspConfigDto {
            enabled: true,
            categories: vec!["containers".into(), "destructibles".into()],
            exact: vec!["ArgonCrystal".into()],
            max_dist_m: 4500.0,
        };

        cfg.save_all_atomic(&path, Some(&esp)).expect("save_all_atomic succeeds");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# keep header"));
        assert!(saved.contains("toggle_autopilot = \"F8\""));

        let mut reloaded = UnifiedTasConfig::default();
        reloaded.apply_toml_str(&saved);
        let mut reloaded_esp = wf_proto::EspConfigDto::default();
        parse_esp_toml_str(&saved, &mut reloaded_esp);

        assert!(!reloaded.on, "walk must stay off on restart");
        assert_eq!(reloaded.profile, MovementProfile::WukongCloud);
        assert!(!reloaded.combat_on);
        assert!(!reloaded.auto_aim);
        assert!(reloaded.weakpoint_only);
        assert!(!reloaded.visible_only);
        assert!((reloaded.aim_smoothness - 0.0).abs() < 1e-6);
        assert!((reloaded.aim_fov_deg - 360.0).abs() < 1e-6);
        assert!((reloaded.combat_range_m - 255.0).abs() < 1e-6);
        assert!((reloaded.loadout.primary.range_m - 255.0).abs() < 1e-6);
        assert!(!reloaded.auto_incarnon);
        assert!(reloaded.auto_ads);
        assert!(!reloaded.autofire);
        assert!(reloaded.abcurves.enabled);
        assert!(!reloaded.abcurves.renderer);
        assert!(!reloaded.abcurves.human_start);
        assert!((reloaded.abcurves.time_scale - 1.75).abs() < 1e-6);
        assert!((reloaded.abcurves.rad_per_count - 0.0012).abs() < 1e-6);
        assert_eq!(reloaded.abcurves.seed, 9999);
        assert_eq!(reloaded.abcurves.renderer_seed, 777);
        assert_eq!(reloaded.abcurves.reanchor_ms, 420);
        assert!(!reloaded.loadout.allow_primary);
        assert!(reloaded.loadout.allow_secondary);
        assert!(reloaded.loadout.allow_melee);
        assert_eq!(reloaded.director_cfg.endless_vote_mode, wf_proto::EndlessVoteMode::Extract);
        assert_eq!(reloaded.director_cfg.endless_min_waves, 15);
        assert!(!reloaded.record_replay);
        assert!(!reloaded.director_enabled);
        assert_eq!(reloaded.director_cfg.target_rotations, 5);
        assert_eq!(reloaded.director_cfg.hack_mode, HackMode::ManualSolverOnly);
        assert_eq!(reloaded.director_cfg.bounty_tier, 4);
        assert!(!reloaded.director_cfg.auto_accept_hub_bounty);
        assert!(!reloaded.director_cfg.bounty_repeat);
        assert!((reloaded.abilities.titania_energy_min - 90.0).abs() < 1e-6);
        assert!(!reloaded.auto_capabilities);
        assert_eq!(reloaded_esp, esp);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

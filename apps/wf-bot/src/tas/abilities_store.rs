//! Persistent `config/abilities.json` storage, sanitization, profile resolution,
//! and process-wide thread-safe accessors for the Ability System (`ADR-0031`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

use wf_autopilot::ability_controller::{HOLD_MAX_MS, HOLD_MIN_MS, PERIODIC_MIN_INTERVAL_S};
use wf_proto::{
    default_profile_key, normalize_suit_key, AbilityProfile, AbilityRuleMode, AbilitySlotRule,
    AbilitySystemConfig, AbilitySystemStateDto, AvatarForm, CastGesture,
};

pub const DEFAULT_ABILITIES_CONFIG_PATH: &str = "config/abilities.json";

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
static CONFIG_PATH_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);
static CONFIG_STORE: OnceLock<RwLock<AbilitySystemConfig>> = OnceLock::new();
static STATE_STORE: OnceLock<RwLock<AbilitySystemStateDto>> = OnceLock::new();

#[cfg(test)]
pub(crate) fn set_config_path_override(path: Option<PathBuf>) {
    *CONFIG_PATH_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = path;
}

#[cfg(test)]
pub(crate) fn reset_for_tests() {
    *config_lock().write().unwrap_or_else(|e| e.into_inner()) = AbilitySystemConfig::default();
    *state_lock().write().unwrap_or_else(|e| e.into_inner()) = default_state();
}

pub fn config_path() -> PathBuf {
    if let Some(p) = CONFIG_PATH_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return p;
    }
    if let Some(p) = std::env::var_os("WF_ABILITIES_CONFIG") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    PathBuf::from(DEFAULT_ABILITIES_CONFIG_PATH)
}

fn default_state() -> AbilitySystemStateDto {
    let mut state = AbilitySystemStateDto::default();
    for (idx, slot) in state.slots.iter_mut().enumerate() {
        slot.slot = (idx + 1) as u8;
    }
    state
}

fn config_lock() -> &'static RwLock<AbilitySystemConfig> {
    CONFIG_STORE.get_or_init(|| RwLock::new(load_or_default(&config_path())))
}

fn state_lock() -> &'static RwLock<AbilitySystemStateDto> {
    STATE_STORE.get_or_init(|| RwLock::new(default_state()))
}

fn sanitize_slot_rule(rule: &mut AbilitySlotRule) {
    match &mut rule.mode {
        AbilityRuleMode::Off | AbilityRuleMode::KeepActive => {}
        AbilityRuleMode::Upkeep { threshold_s } => {
            *threshold_s = if threshold_s.is_finite() {
                threshold_s.max(0.0)
            } else {
                0.0
            };
        }
        AbilityRuleMode::Periodic { interval_s } => {
            *interval_s = if interval_s.is_finite() {
                interval_s.max(PERIODIC_MIN_INTERVAL_S)
            } else {
                PERIODIC_MIN_INTERVAL_S
            };
        }
    }
    if let CastGesture::Hold { hold_ms } = &mut rule.gesture {
        *hold_ms = (*hold_ms).clamp(HOLD_MIN_MS, HOLD_MAX_MS);
    }
    rule.min_energy = if rule.min_energy.is_finite() {
        rule.min_energy.max(0.0)
    } else {
        0.0
    };
}

fn sanitize_profile(profile: &mut AbilityProfile) {
    for slot in &mut profile.slots {
        sanitize_slot_rule(slot);
    }
}

fn sanitize_config(cfg: &mut AbilitySystemConfig) {
    if cfg.version == 0 {
        cfg.version = 1;
    }
    for profile in cfg.profiles.values_mut() {
        sanitize_profile(profile);
    }
}

/// Loads and sanitizes `AbilitySystemConfig` from `path`, falling back to defaults when missing or invalid.
pub fn load_or_default(path: &Path) -> AbilitySystemConfig {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return AbilitySystemConfig::default(),
        Err(e) => {
            eprintln!("[wf-bot] abilities_store read {} failed: {e}; using defaults", path.display());
            return AbilitySystemConfig::default();
        }
    };
    let mut cfg: AbilitySystemConfig = match serde_json::from_str(&raw) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[wf-bot] abilities_store parse {} failed: {e}; using defaults", path.display());
            return AbilitySystemConfig::default();
        }
    };
    sanitize_config(&mut cfg);
    cfg
}

/// Sanitizes and atomically writes `cfg` to `path` via a unique same-directory temp file + rename.
pub fn save_atomic(path: &Path, cfg: &AbilitySystemConfig) -> io::Result<()> {
    let mut sanitized = cfg.clone();
    sanitize_config(&mut sanitized);
    let payload = serde_json::to_string_pretty(&sanitized)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("abilities.json");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));
    std::fs::write(&tmp_path, payload)?;
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

/// Resolves the active profile for `(form, suit_class)`:
/// exact `normalize_suit_key(form, suit_class)` -> `default_profile_key(form)` -> empty default profile.
pub fn resolve_profile(
    cfg: &AbilitySystemConfig,
    form: AvatarForm,
    suit_class: Option<&str>,
) -> (String, AbilityProfile) {
    let exact_key = normalize_suit_key(form, suit_class);
    if let Some(profile) = cfg.profiles.get(&exact_key) {
        return (exact_key, profile.clone());
    }
    let fallback_key = default_profile_key(form);
    if let Some(profile) = cfg.profiles.get(fallback_key) {
        return (fallback_key.to_owned(), profile.clone());
    }
    (exact_key, AbilityProfile::default())
}

/// Loads `config_path()` from disk into the process-wide store.
pub fn init_from_disk() {
    let loaded = load_or_default(&config_path());
    let enabled = loaded.enabled;
    *config_lock().write().unwrap_or_else(|e| e.into_inner()) = loaded;
    state_lock().write().unwrap_or_else(|e| e.into_inner()).enabled = enabled;
}

/// Flushes the in-memory abilities config to disk if the store was initialized.
pub fn flush_to_disk() -> Result<(), String> {
    let Some(lock) = CONFIG_STORE.get() else {
        return Ok(());
    };
    let cfg = lock.read().unwrap_or_else(|e| e.into_inner()).clone();
    let path = config_path();
    save_atomic(&path, &cfg).map_err(|e| format!("save {}: {e}", path.display()))
}

/// Non-blocking best-effort flush for panic/signal hooks; skips silently if locked.
pub fn try_flush_to_disk() {
    let Some(lock) = CONFIG_STORE.get() else {
        return;
    };
    let Ok(guard) = lock.try_read() else {
        return;
    };
    let _ = save_atomic(&config_path(), &guard);
}

pub fn current_config() -> AbilitySystemConfig {
    config_lock().read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn mutate_and_save<F>(f: F) -> Result<AbilitySystemConfig, String>
where
    F: FnOnce(&mut AbilitySystemConfig) -> Result<(), String>,
{
    let path = config_path();
    let committed = {
        let mut guard = config_lock().write().unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        f(&mut next)?;
        sanitize_config(&mut next);
        save_atomic(&path, &next).map_err(|e| format!("save {}: {e}", path.display()))?;
        *guard = next.clone();
        next
    };
    state_lock().write().unwrap_or_else(|e| e.into_inner()).enabled = committed.enabled;
    Ok(committed)
}

pub fn set_enabled(enabled: bool) -> Result<AbilitySystemConfig, String> {
    mutate_and_save(|cfg| {
        cfg.enabled = enabled;
        Ok(())
    })
}

pub fn update_config(new_cfg: AbilitySystemConfig) -> Result<AbilitySystemConfig, String> {
    mutate_and_save(|cfg| {
        *cfg = new_cfg;
        Ok(())
    })
}

pub fn upsert_profile(key: String, profile: AbilityProfile) -> Result<AbilitySystemConfig, String> {
    let clean_key = key.trim().to_owned();
    if clean_key.is_empty() {
        return Err("profile key must not be empty".to_owned());
    }
    mutate_and_save(|cfg| {
        cfg.profiles.insert(clean_key, profile);
        Ok(())
    })
}

pub fn delete_profile(key: &str) -> Result<AbilitySystemConfig, String> {
    let clean_key = key.trim();
    if clean_key.is_empty() {
        return Err("profile key must not be empty".to_owned());
    }
    mutate_and_save(|cfg| {
        cfg.profiles.remove(clean_key);
        Ok(())
    })
}

pub fn latest_state() -> AbilitySystemStateDto {
    state_lock().read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn publish_state(state: AbilitySystemStateDto) {
    *state_lock().write().unwrap_or_else(|e| e.into_inner()) = state;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("wf_abilities_{tag}_{}_{nanos}_{seq}", std::process::id()))
    }

    fn upkeep_profile(threshold_s: f32) -> AbilityProfile {
        let mut p = AbilityProfile::default();
        p.slots[0] = AbilitySlotRule {
            mode: AbilityRuleMode::Upkeep { threshold_s },
            gesture: CastGesture::Tap,
            min_energy: 35.0,
            auto_start: true,
        };
        p
    }

    #[test]
    fn load_or_default_returns_default_when_missing_or_corrupt() {
        let dir = unique_temp_dir("missing");
        let missing = dir.join("abilities.json");
        let cfg = load_or_default(&missing);
        assert_eq!(cfg, AbilitySystemConfig::default());
        assert_eq!(cfg.version, 1);
        assert!(!cfg.enabled);
        assert!(cfg.profiles.is_empty());

        std::fs::create_dir_all(&dir).unwrap();
        let corrupt = dir.join("corrupt.json");
        std::fs::write(&corrupt, "{ not valid json").unwrap();
        assert_eq!(load_or_default(&corrupt), AbilitySystemConfig::default());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_atomic_and_load_sanitize_bounds_and_leave_no_temp_files() {
        let dir = unique_temp_dir("atomic");
        let path = dir.join("nested").join("abilities.json");

        let mut profile = AbilityProfile::default();
        profile.slots[0] = AbilitySlotRule {
            mode: AbilityRuleMode::Upkeep { threshold_s: -2.5 },
            gesture: CastGesture::Hold { hold_ms: 40 },
            min_energy: -15.0,
            auto_start: false,
        };
        profile.slots[1] = AbilitySlotRule {
            mode: AbilityRuleMode::Periodic { interval_s: 0.05 },
            gesture: CastGesture::Hold { hold_ms: 9000 },
            min_energy: 50.0,
            auto_start: true,
        };
        profile.slots[2] = AbilitySlotRule {
            mode: AbilityRuleMode::KeepActive,
            gesture: CastGesture::Tap,
            min_energy: 0.0,
            auto_start: false,
        };

        let mut cfg = AbilitySystemConfig::default();
        cfg.version = 0;
        cfg.enabled = true;
        cfg.profiles.insert("warframe:volt".to_owned(), profile);

        save_atomic(&path, &cfg).expect("initial save_atomic");
        // Second save verifies atomic overwrite of existing file on both Windows and Linux.
        save_atomic(&path, &cfg).expect("overwrite save_atomic");

        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "temp files must not remain after atomic rename");

        let loaded = load_or_default(&path);
        assert_eq!(loaded.version, 1);
        assert!(loaded.enabled);
        let p = loaded.profiles.get("warframe:volt").expect("volt profile");
        assert_eq!(p.slots[0].mode, AbilityRuleMode::Upkeep { threshold_s: 0.0 });
        assert_eq!(p.slots[0].gesture, CastGesture::Hold { hold_ms: 150 });
        assert_eq!(p.slots[0].min_energy, 0.0);
        assert_eq!(p.slots[1].mode, AbilityRuleMode::Periodic { interval_s: 0.25 });
        assert_eq!(p.slots[1].gesture, CastGesture::Hold { hold_ms: 2000 });
        assert_eq!(p.slots[1].min_energy, 50.0);
        assert_eq!(p.slots[2].mode, AbilityRuleMode::KeepActive);

        // Also verify load_or_default clamps raw unsanitized JSON from disk.
        let raw_bad = r#"{
            "version": 0,
            "enabled": true,
            "profiles": {
                "warframe:default": {
                    "slots": [
                        { "mode": { "kind": "upkeep", "threshold_s": -9.0 }, "gesture": { "kind": "hold", "hold_ms": 10 }, "min_energy": -1.0, "auto_start": false },
                        { "mode": { "kind": "periodic", "interval_s": 0.01 }, "gesture": { "kind": "hold", "hold_ms": 5000 }, "min_energy": 12.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false },
                        { "mode": { "kind": "off" }, "gesture": { "kind": "tap" }, "min_energy": 25.0, "auto_start": false }
                    ]
                }
            }
        }"#;
        std::fs::write(&path, raw_bad).unwrap();
        let clamped = load_or_default(&path);
        assert_eq!(clamped.version, 1);
        let def_p = clamped.profiles.get("warframe:default").unwrap();
        assert_eq!(def_p.slots[0].mode, AbilityRuleMode::Upkeep { threshold_s: 0.0 });
        assert_eq!(def_p.slots[0].gesture, CastGesture::Hold { hold_ms: 150 });
        assert_eq!(def_p.slots[0].min_energy, 0.0);
        assert_eq!(def_p.slots[1].mode, AbilityRuleMode::Periodic { interval_s: 0.25 });
        assert_eq!(def_p.slots[1].gesture, CastGesture::Hold { hold_ms: 2000 });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_profile_prefers_exact_then_form_default_then_empty() {
        let mut cfg = AbilitySystemConfig::default();
        let volt_key = normalize_suit_key(AvatarForm::Warframe, Some("Volt"));
        let wf_default_key = default_profile_key(AvatarForm::Warframe).to_owned();
        let volt_profile = upkeep_profile(2.0);
        let default_wf_profile = upkeep_profile(1.0);

        cfg.profiles.insert(volt_key.clone(), volt_profile.clone());
        cfg.profiles.insert(wf_default_key.clone(), default_wf_profile.clone());

        // Exact match with Prime normalization wins over warframe:default.
        let (key, resolved) = resolve_profile(&cfg, AvatarForm::Warframe, Some("VoltPrime"));
        assert_eq!(key, volt_key);
        assert_eq!(resolved, volt_profile);

        // Unknown warframe falls back to warframe:default when present.
        let (key, resolved) = resolve_profile(&cfg, AvatarForm::Warframe, Some("SarynPrime"));
        assert_eq!(key, wf_default_key);
        assert_eq!(resolved, default_wf_profile);

        // Form without exact or default entry returns (exact_key, empty AbilityProfile).
        let mech_key = normalize_suit_key(AvatarForm::Necramech, Some("Voidrig"));
        let (key, resolved) = resolve_profile(&cfg, AvatarForm::Necramech, Some("Voidrig"));
        assert_eq!(key, mech_key);
        assert_eq!(resolved, AbilityProfile::default());
    }

    #[test]
    fn global_store_accessors_persist_and_publish_state() {
        let _guard = crate::tas::dev_api::tests::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = unique_temp_dir("global");
        let path = dir.join("abilities.json");
        set_config_path_override(Some(path.clone()));
        reset_for_tests();

        init_from_disk();
        assert!(!current_config().enabled);

        let after_enable = set_enabled(true).expect("set_enabled");
        assert!(after_enable.enabled);
        assert!(current_config().enabled);
        assert!(latest_state().enabled);
        assert!(load_or_default(&path).enabled);

        assert!(upsert_profile("   ".to_owned(), AbilityProfile::default()).is_err());
        assert!(delete_profile("").is_err());

        let prof = upkeep_profile(1.5);
        let after_upsert =
            upsert_profile("warframe:volt".to_owned(), prof.clone()).expect("upsert_profile");
        assert_eq!(after_upsert.profiles.get("warframe:volt"), Some(&prof));
        assert_eq!(load_or_default(&path).profiles.get("warframe:volt"), Some(&prof));

        let after_delete = delete_profile("warframe:volt").expect("delete_profile");
        assert!(!after_delete.profiles.contains_key("warframe:volt"));
        assert!(!load_or_default(&path).profiles.contains_key("warframe:volt"));

        let mut replacement = AbilitySystemConfig::default();
        replacement.enabled = false;
        replacement.profiles.insert("operator:default".to_owned(), prof.clone());
        let after_update = update_config(replacement).expect("update_config");
        assert!(!after_update.enabled);
        assert!(!latest_state().enabled);
        assert_eq!(after_update.profiles.get("operator:default"), Some(&prof));
        assert_eq!(load_or_default(&path).profiles.get("operator:default"), Some(&prof));

        let mut dto = AbilitySystemStateDto::default();
        dto.enabled = true;
        dto.form = AvatarForm::Archwing;
        dto.active_profile_key = "archwing:amesha".to_owned();
        publish_state(dto.clone());
        assert_eq!(latest_state(), dto);

        reset_for_tests();
        set_config_path_override(None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

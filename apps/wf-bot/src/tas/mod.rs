pub mod abilities_store;
pub mod config;
pub mod dev_api;
pub mod engine;

pub use dev_api::{configured_port, start as start_dev_api};
pub use engine::{parse_profile, profile_label, start, TasConfig, ALL_PROFILES, CONFIG, TELEMETRY};

/// Persists all in-memory settings (`config/tas.toml` including ESP + `config/abilities.json`).
pub fn persist_all_settings() {
    let esp = dev_api::current_esp_config();
    if let Err(e) = engine::save_all_default_tas_toml(Some(&esp)) {
        eprintln!("[wf-bot] save config/tas.toml failed: {e}");
    }
    if let Err(e) = abilities_store::flush_to_disk() {
        eprintln!("[wf-bot] save config/abilities.json failed: {e}");
    }
}

/// Non-blocking best-effort settings flush for panic/console handlers.
pub fn try_persist_all_settings() {
    if let Ok(cfg) = CONFIG.try_lock() {
        let cfg = cfg.clone();
        let esp = dev_api::try_current_esp_config();
        let _ = engine::save_all_to_toml(&engine::tas_toml_path(), &cfg, esp.as_ref());
    }
    abilities_store::try_flush_to_disk();
}

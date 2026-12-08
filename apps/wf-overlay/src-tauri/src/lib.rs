use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State, WebviewWindow};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

#[cfg(target_os = "linux")]
mod wayland;

pub const DEFAULT_DAEMON_PORT: u16 = 17845;
pub const MODE_CHANGED_EVENT: &str = "overlay://mode-changed";
pub const MAIN_WINDOW_LABEL: &str = "main";

const HUD_SIZE: (f64, f64) = (320.0, 56.0);
const PANEL_SIZE: (f64, f64) = (420.0, 620.0);

#[derive(Default)]
struct OverlayState {
    expanded: AtomicBool,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct ModeChangedPayload {
    expanded: bool,
}

pub fn parse_daemon_port(raw: Option<&str>) -> u16 {
    raw.and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&port| port > 0)
        .unwrap_or(DEFAULT_DAEMON_PORT)
}

#[tauri::command]
fn get_daemon_port() -> u16 {
    parse_daemon_port(std::env::var("WF_TAS_PORT").ok().as_deref())
}

fn apply_overlay_mode(window: &WebviewWindow, expanded: bool) -> Result<(), String> {
    window
        .set_ignore_cursor_events(!expanded)
        .map_err(|err| format!("failed to update cursor passthrough: {err}"))?;

    let (width, height) = if expanded { PANEL_SIZE } else { HUD_SIZE };
    set_window_size(window, width, height)?;

    if expanded {
        let _ = window.set_focus();
    }

    window
        .emit(MODE_CHANGED_EVENT, ModeChangedPayload { expanded })
        .map_err(|err| format!("failed to emit {MODE_CHANGED_EVENT}: {err}"))?;

    Ok(())
}

/// На Wayland слой меняет размер через GTK, иначе — как раньше, через tao.
fn set_window_size(window: &WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if wayland::resize_layer_surface(window, width, height)? {
        return Ok(());
    }

    window
        .set_size(Size::Logical(LogicalSize::new(width, height)))
        .map_err(|err| format!("failed to resize overlay window: {err}"))
}

/// Переключает HUD ⇄ панель; общий код обработчика плагина и портала GlobalShortcuts.
fn toggle_overlay(app: &AppHandle) {
    let state = app.state::<OverlayState>();
    let next_expanded = !state.expanded.load(Ordering::SeqCst);
    state.expanded.store(next_expanded, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = apply_overlay_mode(&window, next_expanded);
    }
}

/// Плагин `global-shortcut` работает на X11 и Windows; на Wayland клавишу регистрирует портал
/// GlobalShortcuts, не блокируя `setup`.
fn register_toggle_shortcut(
    app: &AppHandle,
    shortcut: Shortcut,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    if wayland::spawn_portal_shortcut(app) {
        return Ok(());
    }

    app.global_shortcut().register(shortcut)?;
    Ok(())
}

#[tauri::command]
fn set_overlay_expanded(
    app: AppHandle,
    state: State<'_, OverlayState>,
    expanded: bool,
) -> Result<(), String> {
    state.expanded.store(expanded, Ordering::SeqCst);
    let window = app
        .get_webview_window(MAIN_WINDOW_LABEL)
        .ok_or_else(|| format!("window '{MAIN_WINDOW_LABEL}' not found"))?;
    apply_overlay_mode(&window, expanded)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let toggle_shortcut = Shortcut::new(None, Code::Insert);

    tauri::Builder::default()
        .manage(OverlayState::default())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if shortcut == &toggle_shortcut && event.state == ShortcutState::Pressed {
                        toggle_overlay(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                // Окно создаётся скрытым (`visible: false` в `tauri.conf.json`): слой Wayland
                // инициализируется до показа, а `set_ignore_cursor_events` внутри `apply_overlay_mode` —
                // только после (D9, tao #1409).
                #[cfg(target_os = "linux")]
                wayland::init_layer_surface(&window)?;
                window.show()?;
                let _ = apply_overlay_mode(&window, false);
            }
            register_toggle_shortcut(app.handle(), toggle_shortcut)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_daemon_port,
            set_overlay_expanded,
        ])
        .run(tauri::generate_context!())
        .expect("error while running wf-overlay Tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daemon_port_defaults_and_validates() {
        assert_eq!(parse_daemon_port(None), DEFAULT_DAEMON_PORT);
        assert_eq!(parse_daemon_port(Some("")), DEFAULT_DAEMON_PORT);
        assert_eq!(parse_daemon_port(Some("0")), DEFAULT_DAEMON_PORT);
        assert_eq!(parse_daemon_port(Some("not-a-port")), DEFAULT_DAEMON_PORT);
        assert_eq!(parse_daemon_port(Some("18000")), 18000);
        assert_eq!(parse_daemon_port(Some(" 17846 ")), 17846);
    }
}

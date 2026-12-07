use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Position, Size,
    State, WebviewWindow,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

pub const DEFAULT_DAEMON_PORT: u16 = 17845;
pub const MODE_CHANGED_EVENT: &str = "overlay://mode-changed";
pub const MAIN_WINDOW_LABEL: &str = "main";
pub const ESP_WINDOW_LABEL: &str = "esp";

const HUD_SIZE: (f64, f64) = (320.0, 56.0);
const PANEL_SIZE: (f64, f64) = (420.0, 620.0);

#[derive(Default)]
struct OverlayState {
    expanded: AtomicBool,
    esp_bounds: Mutex<(bool, [i32; 4])>,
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
    window
        .set_size(Size::Logical(LogicalSize::new(width, height)))
        .map_err(|err| format!("failed to resize overlay window: {err}"))?;

    if expanded {
        let _ = window.set_focus();
    }

    window
        .emit(MODE_CHANGED_EVENT, ModeChangedPayload { expanded })
        .map_err(|err| format!("failed to emit {MODE_CHANGED_EVENT}: {err}"))?;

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

#[tauri::command]
fn sync_esp_window(
    app: AppHandle,
    state: State<'_, OverlayState>,
    visible: bool,
    rect: [i32; 4],
) -> Result<(), String> {
    let want_visible = visible && rect[2] > 0 && rect[3] > 0;
    let mut guard = state.esp_bounds.lock().unwrap_or_else(|e| e.into_inner());
    if *guard == (want_visible, rect) {
        return Ok(());
    }
    let window = app
        .get_webview_window(ESP_WINDOW_LABEL)
        .ok_or_else(|| format!("window '{ESP_WINDOW_LABEL}' not found"))?;
    if !want_visible {
        let _ = window.hide();
        *guard = (false, rect);
        return Ok(());
    }
    let _ = window.set_ignore_cursor_events(true);
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(rect[0], rect[1])));
    let _ = window.set_size(Size::Physical(PhysicalSize::new(
        rect[2] as u32,
        rect[3] as u32,
    )));
    let _ = window.show();
    *guard = (true, rect);
    Ok(())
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
                        let state = app.state::<OverlayState>();
                        let next_expanded = !state.expanded.load(Ordering::SeqCst);
                        state.expanded.store(next_expanded, Ordering::SeqCst);
                        if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                            let _ = apply_overlay_mode(&window, next_expanded);
                        }
                    }
                })
                .build(),
        )
        .setup(move |app| {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
                let _ = apply_overlay_mode(&window, false);
            }
            if let Some(esp_window) = app.get_webview_window(ESP_WINDOW_LABEL) {
                let _ = esp_window.set_ignore_cursor_events(true);
                let _ = esp_window.hide();
            }
            app.global_shortcut().register(toggle_shortcut)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_daemon_port,
            set_overlay_expanded,
            sync_esp_window,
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

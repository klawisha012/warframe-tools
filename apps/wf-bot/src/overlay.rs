//! Embedded Tauri v2 click-through HUD, control panel, and ESP overlay inside `wf-bot`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Position, RunEvent,
    Size, State, WebviewWindow,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

pub const DEFAULT_DAEMON_PORT: u16 = 17845;
pub const MODE_CHANGED_EVENT: &str = "overlay://mode-changed";
pub const MAIN_WINDOW_LABEL: &str = "main";
pub const ESP_WINDOW_LABEL: &str = "esp";

const PANEL_SIZE: (f64, f64) = (1240.0, 800.0);
const MONITOR_MARGIN: f64 = 48.0;

fn clamp_panel_size(monitor_logical: Option<(f64, f64)>) -> (f64, f64) {
    match monitor_logical {
        Some((mw, mh)) if mw > MONITOR_MARGIN && mh > MONITOR_MARGIN => (
            PANEL_SIZE.0.min((mw - MONITOR_MARGIN).max(320.0)),
            PANEL_SIZE.1.min((mh - MONITOR_MARGIN).max(240.0)),
        ),
        _ => PANEL_SIZE,
    }
}

fn target_panel_size(window: &WebviewWindow) -> (f64, f64) {
    let monitor_logical = window.current_monitor().ok().flatten().map(|m| {
        let scale = m.scale_factor().max(0.5);
        (m.size().width as f64 / scale, m.size().height as f64 / scale)
    });
    clamp_panel_size(monitor_logical)
}

struct OverlayState {
    expanded: AtomicBool,
    esp_bounds: Mutex<(bool, [i32; 4])>,
    daemon_port: u16,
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
fn get_daemon_port(state: State<'_, OverlayState>) -> u16 {
    state.daemon_port
}

fn apply_overlay_mode(window: &WebviewWindow, expanded: bool) -> Result<(), String> {
    if expanded {
        let (width, height) = target_panel_size(window);
        set_window_size(window, width, height)?;
        window
            .show()
            .map_err(|err| format!("failed to show overlay window: {err}"))?;
        // Apply after show so GTK/Wayland does not fail on unrealized window (tao #1409).
        window
            .set_ignore_cursor_events(false)
            .map_err(|err| format!("failed to update cursor passthrough: {err}"))?;
        let _ = window.set_focus();
    } else {
        window
            .hide()
            .map_err(|err| format!("failed to hide overlay window: {err}"))?;
    }

    window
        .emit(MODE_CHANGED_EVENT, ModeChangedPayload { expanded })
        .map_err(|err| format!("failed to emit {MODE_CHANGED_EVENT}: {err}"))?;

    Ok(())
}

#[cfg(windows)]
fn exclude_window_from_capture(window: &WebviewWindow) {
    #[link(name = "user32")]
    extern "system" {
        fn SetWindowDisplayAffinity(hwnd: isize, affinity: u32) -> i32;
    }
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;
    if let Ok(hwnd) = window.hwnd() {
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd.0 as isize, WDA_EXCLUDEFROMCAPTURE);
        }
    }
}

#[cfg(not(windows))]
fn exclude_window_from_capture(_window: &WebviewWindow) {}

/// На Wayland слой меняет размер через GTK, иначе — как раньше, через tao.
fn set_window_size(window: &WebviewWindow, width: f64, height: f64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if crate::wayland::resize_layer_surface(window, width, height)? {
        return Ok(());
    }

    window
        .set_size(Size::Logical(LogicalSize::new(width, height)))
        .map_err(|err| format!("failed to resize overlay window: {err}"))
}

/// Переключает HUD ⇄ панель; общий код обработчика плагина и портала GlobalShortcuts.
pub(crate) fn toggle_overlay(app: &AppHandle) {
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
    if crate::wayland::spawn_portal_shortcut(app) {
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
    let _ = window.set_position(Position::Physical(PhysicalPosition::new(rect[0], rect[1])));
    let _ = window.set_size(Size::Physical(PhysicalSize::new(
        rect[2] as u32,
        rect[3] as u32,
    )));
    let _ = window.show();
    // Apply cursor passthrough after show so GTK/Wayland does not fail on unrealized window (tao #1409).
    let _ = window.set_ignore_cursor_events(true);
    *guard = (true, rect);
    Ok(())
}

pub fn run(port: u16, on_exit: impl FnOnce() + Send + 'static) {
    let toggle_shortcut = Shortcut::new(None, Code::Insert);
    let exit_hook = Mutex::new(Some(on_exit));

    let app = tauri::Builder::default()
        .manage(OverlayState {
            expanded: AtomicBool::new(false),
            esp_bounds: Mutex::new((false, [0; 4])),
            daemon_port: port,
        })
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
                // инициализируется до показа, окно остаётся полностью скрытым до нажатия Insert.
                #[cfg(target_os = "linux")]
                crate::wayland::init_layer_surface(&window)?;
                let (width, height) = target_panel_size(&window);
                let _ = set_window_size(&window, width, height);
                #[cfg(not(target_os = "linux"))]
                let _ = window.center();
                let _ = window.hide();
            }
            if let Some(esp_window) = app.get_webview_window(ESP_WINDOW_LABEL) {
                exclude_window_from_capture(&esp_window);
                #[cfg(windows)]
                let _ = esp_window.set_ignore_cursor_events(true);
                let _ = esp_window.hide();
            }
            let _ = register_toggle_shortcut(app.handle(), toggle_shortcut);

            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("wf-bot-shutdown-watch".to_owned())
                .spawn(move || {
                    while !crate::tas::engine::shutdown_requested() {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    handle.exit(0);
                })
                .ok();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_daemon_port,
            set_overlay_expanded,
            sync_esp_window,
        ])
        .build(tauri::generate_context!())
        .expect("error while building wf-bot Tauri application");

    app.run(move |_app_handle, event| {
        if matches!(event, RunEvent::ExitRequested { .. }) {
            crate::tas::persist_all_settings();
        } else if matches!(event, RunEvent::Exit) {
            if let Some(cb) = exit_hook.lock().unwrap_or_else(|e| e.into_inner()).take() {
                cb();
            }
        }
    });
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

    #[test]
    fn panel_size_clamps_to_monitor_with_margin() {
        assert_eq!(clamp_panel_size(None), PANEL_SIZE);
        assert_eq!(clamp_panel_size(Some((1920.0, 1080.0))), PANEL_SIZE);
        assert_eq!(clamp_panel_size(Some((1280.0, 720.0))), (1232.0, 672.0));
    }
}

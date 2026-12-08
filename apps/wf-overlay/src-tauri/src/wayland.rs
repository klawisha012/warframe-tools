//! Оверлей на Wayland (ADR 0029, решение D9): слой `overlay` поверх всех окон и клавиша `Insert` через портал
//! GlobalShortcuts. KWin игнорирует `x`, `y` и `alwaysOnTop` обычного Wayland-окна, а `global-hotkey`
//! регистрирует клавишу, но события не доставляет.
//!
//! Функции `gtk-layer-shell` объявлены руками: одноимённый крейт собран против gtk 0.18, а Tauri 2.13
//! использует gtk 0.19, и их типы не совпадают. Сигнатуры и значения enum скопированы из `gtk-layer-shell.h`
//! версии 0.10.

use std::os::raw::c_int;
use std::pin::pin;

use ashpd::desktop::{
    global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut},
    CreateSessionOptions,
};
use futures_util::StreamExt;
use gtk::{
    glib::translate::ToGlibPtr,
    prelude::{GtkWindowExt, WidgetExt},
};
use tauri::{AppHandle, WebviewWindow};

/// Отступ слоя от верхнего и левого края экрана вместо `x: 24, y: 24` из `tauri.conf.json`.
const EDGE_MARGIN: c_int = 24;

/// Идентификатор клавиши в портале: событие `Activated` приходит с ним.
const TOGGLE_SHORTCUT_ID: &str = "toggle-panel";

#[repr(i32)]
#[derive(Clone, Copy)]
enum GtkLayerShellLayer {
    Overlay = 3,
}

#[repr(i32)]
#[derive(Clone, Copy)]
enum GtkLayerShellEdge {
    Left = 0,
    Top = 2,
}

#[repr(i32)]
#[derive(Clone, Copy)]
enum GtkLayerShellKeyboardMode {
    OnDemand = 2,
}

#[link(name = "gtk-layer-shell")]
extern "C" {
    fn gtk_layer_is_supported() -> c_int;
    fn gtk_layer_init_for_window(window: *mut gtk::ffi::GtkWindow);
    fn gtk_layer_set_layer(window: *mut gtk::ffi::GtkWindow, layer: GtkLayerShellLayer);
    fn gtk_layer_set_anchor(
        window: *mut gtk::ffi::GtkWindow,
        edge: GtkLayerShellEdge,
        anchor_to_edge: c_int,
    );
    fn gtk_layer_set_margin(
        window: *mut gtk::ffi::GtkWindow,
        edge: GtkLayerShellEdge,
        margin_size: c_int,
    );
    fn gtk_layer_set_keyboard_mode(
        window: *mut gtk::ffi::GtkWindow,
        mode: GtkLayerShellKeyboardMode,
    );
}

/// Инициализирует слой. Вызывается в `setup` до показа окна (`visible: false`): по заголовку
/// `gtk_layer_init_for_window` должна идти до realize. На X11 ничего не делает — там окно
/// позиционирует tao по `x`/`y`.
pub fn init_layer_surface(window: &WebviewWindow) -> Result<(), String> {
    if !layer_shell_supported() {
        return Ok(());
    }
    let gtk_window = gtk_window(window)?;
    let toplevel: &gtk::Window = gtk_window.as_ref();
    let ptr: *mut gtk::ffi::GtkWindow = toplevel.to_glib_none().0;
    // Безопасно: окно живёт всё время работы приложения, функции рассчитаны на окно верхнего уровня.
    unsafe {
        gtk_layer_init_for_window(ptr);
        gtk_layer_set_layer(ptr, GtkLayerShellLayer::Overlay);
        gtk_layer_set_anchor(ptr, GtkLayerShellEdge::Top, true as c_int);
        gtk_layer_set_anchor(ptr, GtkLayerShellEdge::Left, true as c_int);
        gtk_layer_set_margin(ptr, GtkLayerShellEdge::Top, EDGE_MARGIN);
        gtk_layer_set_margin(ptr, GtkLayerShellEdge::Left, EDGE_MARGIN);
        // Раскрытой панели нужен ввод; по умолчанию режим NONE — окно клавиатуру не получает.
        gtk_layer_set_keyboard_mode(ptr, GtkLayerShellKeyboardMode::OnDemand);
    }
    Ok(())
}

/// Меняет размер слоя способом из заголовка `gtk-layer-shell`: `set_size` tao KWin может не отрисовать.
/// Возвращает `false` вне Wayland (обычное окно, размер задаёт tao). Только главный поток: вызовы GTK.
pub fn resize_layer_surface(
    window: &WebviewWindow,
    width: f64,
    height: f64,
) -> Result<bool, String> {
    if !layer_shell_supported() {
        return Ok(false);
    }
    let gtk_window = gtk_window(window)?;
    gtk_window.set_size_request(width as i32, height as i32);
    // Заставляет окно принять новый size request.
    gtk_window.resize(1, 1);
    Ok(true)
}

/// Регистрирует `Insert` через портал GlobalShortcuts. Возвращает `true`, если взяла клавишу на себя
/// (Wayland); на X11 — `false`, там работает плагин. Ответ портала (диалог подтверждения) ждёт фоновая
/// задача, чтобы не блокировать `setup`; ошибка не фатальна — HUD продолжает работать.
pub fn spawn_portal_shortcut(app: &AppHandle) -> bool {
    if !layer_shell_supported() {
        return false;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = listen_portal_shortcuts(app).await {
            // Портал выводит app id из systemd-юнита процесса и требует `<app id>.desktop`: из шелла без
            // `app-*.scope` (агент, cron) он отвечает `An app id is required`.
            eprintln!(
                "wf-overlay: GlobalShortcuts portal unavailable, Insert does not toggle the panel: {err}. \
                 The portal needs an app id: start the overlay from a desktop entry or a KDE-launched terminal"
            );
        }
    });
    true
}

async fn listen_portal_shortcuts(app: AppHandle) -> Result<(), ashpd::Error> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal
        .create_session(CreateSessionOptions::default())
        .await?;
    // `Insert` — имя keysym XKB, как требует портал.
    portal
        .bind_shortcuts(
            &session,
            &[
                NewShortcut::new(TOGGLE_SHORTCUT_ID, "Toggle WF Overlay panel")
                    .preferred_trigger("Insert"),
            ],
            None,
            BindShortcutsOptions::default(),
        )
        .await?;
    let mut activated = pin!(portal.receive_activated().await?);
    while let Some(event) = activated.next().await {
        if event.shortcut_id() == TOGGLE_SHORTCUT_ID {
            // Событие портала приходит в задаче tokio, а окно и GTK живут на главном потоке.
            let toggler = app.clone();
            let _ = app.run_on_main_thread(move || crate::toggle_overlay(&toggler));
        }
    }
    Ok(())
}

fn layer_shell_supported() -> bool {
    // Первый вызов блокируется на Wayland roundtrip, дальше результат закэширован (заголовок).
    unsafe { gtk_layer_is_supported() != 0 }
}

fn gtk_window(window: &WebviewWindow) -> Result<gtk::ApplicationWindow, String> {
    window
        .gtk_window()
        .map_err(|err| format!("failed to get the GTK window: {err}"))
}

//! Window, tray, menu bar and global shortcut behaviour.
//!
//! macOS uses Option+Space to toggle the floating panel, Escape hides it and
//! Command+, opens settings. Windows keeps the same Escape/Command behaviour in
//!-app and does not claim a global hotkey it cannot own; the accelerator is
//! reported as unassigned so the UI can say so rather than implying support.

use crate::error::Result;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};

pub const MAIN_WINDOW: &str = "main";
const EVENT_TOGGLE: &str = "hefty://toggle";
const EVENT_SETTINGS: &str = "hefty://settings";
const EVENT_ESCAPE: &str = "hefty://escape";

/// Show the panel and focus it.
pub fn show_and_focus<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Toggle visibility, which is what the global shortcut triggers.
pub fn toggle<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        match w.is_visible() {
            Ok(true) => {
                let _ = w.hide();
            }
            _ => show_and_focus(app),
        }
    }
}

fn hide<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.hide();
    }
}

/// Build the application menu.
fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?;
    let index_now = MenuItem::with_id(app, "index_now", "Rebuild Index", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Hefty Search", true, Some("CmdOrCtrl+Q"))?;

    let app_menu = Submenu::with_items(
        app,
        "Hefty Search",
        true,
        &[&settings, &PredefinedMenuItem::separator(app)?, &quit],
    )?;
    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &index_now,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;

    Menu::with_items(app, &[&app_menu, &file_menu, &edit_menu, &window_menu])
}

/// Install the tray icon, menu and global shortcut.
pub fn install<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    let menu = build_menu(app).map_err(|e| {
        crate::error::HeftyError::new(
            crate::error::ErrorKind::Internal,
            format!("Could not build the application menu: {e}"),
            "Restart Hefty Search. If it persists, report this as a bug.",
        )
    })?;

    let tray = TrayIconBuilder::with_id("hefty-tray")
        .menu(&menu)
        .tooltip("Hefty Search")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "settings" => {
                let _ = app.emit(EVENT_SETTINGS, ());
                show_and_focus(app);
            }
            "index_now" => {
                let _ = app.emit("hefty://reindex", ());
                show_and_focus(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Left click toggles the panel, matching the reference behaviour of
            // clicking the menubar item to summon search.
            if let tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            } = event
            {
                toggle(tray.app_handle());
            }
        })
        .build(app)
        .map_err(|e| {
            crate::error::HeftyError::new(
                crate::error::ErrorKind::Internal,
                format!("Could not create the menu bar icon: {e}"),
                "Restart Hefty Search. If it persists, report this as a bug.",
            )
        })?;

    // Keep the tray alive for the process lifetime.
    app.manage(tray);
    install_shortcut(app);
    Ok(())
}

/// Register the global summon shortcut for the current platform.
///
/// `global-hotkey` 0.8 exposes typed constructors rather than a parser, so the
/// combination is built from `Modifiers` and `Code` instead of a string.
fn install_shortcut<R: Runtime>(_app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    {
        use global_hotkey::hotkey::{Code, HotKey, Modifiers};
        use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

        let app = _app.clone();
        let shortcut = Shortcut::new(Some(Modifiers::ALT), Code::Space);

        if app.global_shortcut().register(shortcut).is_err() {
            // Another application owns the combination. Say so rather than
            // failing silently; the tray and the in-app key still work.
            let _ = app.emit(
                EVENT_TOGGLE,
                "The Option+Space shortcut is already claimed by another application",
            );
            return;
        }
        let owned: HotKey = shortcut;
        // Registration of the handler can fail if the shortcut was just claimed
        // elsewhere; the emit tells the UI rather than leaving a dead key.
        let registered = app
            .global_shortcut()
            .on_shortcut(owned, move |app, _s, event| {
                if event.state() == ShortcutState::Pressed {
                    toggle(app);
                }
            });
        if registered.is_err() {
            let _ = app.emit(
                EVENT_TOGGLE,
                "The Option+Space handler could not be attached; use the menu bar icon instead.",
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Windows/Linux global hotkeys are not registered yet. The UI reads
        // this event to show the accelerator as unassigned instead of implying
        // a working global shortcut.
        let _ = _app.emit(
            EVENT_TOGGLE,
            "Global summon shortcut is not available on this platform yet",
        );
    }
}

/// Handle a keyboard event forwarded from the webview.
///
/// Tauri's window-level shortcut handler cannot reliably intercept keys while
/// the webview has focus on every platform, so the frontend forwards Escape and
/// Command+, here. Both paths converge on the same behaviour.
pub fn handle_window_event<R: Runtime>(window: &WebviewWindow<R>, event: &str) {
    match event {
        // Escape hides the panel.
        "escape" => {
            let _ = window.app_handle().emit(EVENT_ESCAPE, ());
            hide(window.app_handle());
        }
        // Command+, opens settings.
        "settings" => {
            let _ = window.app_handle().emit(EVENT_SETTINGS, ());
            show_and_focus(window.app_handle());
        }
        _ => {}
    }
}

/// Event names the frontend listens for.
pub mod events {
    pub const TOGGLE: &str = "hefty://toggle";
    pub const SETTINGS: &str = "hefty://settings";
    pub const ESCAPE: &str = "hefty://escape";
    pub const REINDEX: &str = "hefty://reindex";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_names_are_stable_strings() {
        // The frontend hard-codes these; a rename here is a breaking change.
        assert_eq!(events::TOGGLE, EVENT_TOGGLE);
        assert_eq!(events::SETTINGS, EVENT_SETTINGS);
        assert_eq!(events::ESCAPE, EVENT_ESCAPE);
    }
}

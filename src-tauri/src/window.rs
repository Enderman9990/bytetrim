//! Closing to the tray, so the app reopens at once and a share link stays up.

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const TRAY: &str = "main";

/// Bring the window back and take the icon out of the tray.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_visible(false);
    }
}

/// Hide the window behind a tray icon. It stays open if no icon can be made.
pub fn hide(app: &AppHandle) -> tauri::Result<()> {
    match app.tray_by_id(TRAY) {
        Some(tray) => tray.set_visible(true)?,
        None => build(app)?,
    }
    if let Some(window) = app.get_webview_window("main") {
        window.hide()?;
    }
    Ok(())
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open ByteTrim", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", "Exit", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id(TRAY)
        .tooltip("ByteTrim")
        .menu(&Menu::with_items(app, &[&open, &exit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show(app),
            "exit" => app.exit(0),
            _ => {}
        })
        // Linux trays only offer the menu; elsewhere a click opens the app.
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Hide to the tray and come back, for CI to run on each system.
pub fn self_test(app: &AppHandle) -> Result<(), String> {
    let window = app.get_webview_window("main").ok_or("No window")?;
    let visible = || window.is_visible().map_err(|e| e.to_string());
    hide(app).map_err(|e| e.to_string())?;
    if visible()? || app.tray_by_id(TRAY).is_none() {
        return Err("The window did not go to the tray".into());
    }
    show(app);
    if !visible()? {
        return Err("The window did not come back".into());
    }
    Ok(())
}

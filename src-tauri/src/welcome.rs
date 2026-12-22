//! The first-run window: a short introduction, shown once when VEX has never run for this user, and again when asked.

use std::path::Path;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const WELCOME: &str = "welcome";

/// VEX has never run here. Every start writes the app list, so someone who has used VEX without changing a setting is
/// not greeted as new after an update.
pub fn is_new(no_settings: bool, dir: &Path) -> bool {
    no_settings && !["launcher-apps.json", "hub.json", "chats.json", "launcher.json"].iter().any(|f| dir.join(f).exists())
}

/// Never from the event-handler thread (see `open_settings`).
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(WELCOME) {
        w.unminimize()?;
        return w.set_focus();
    }
    WebviewWindowBuilder::new(app, WELCOME, WebviewUrl::App("welcome.html".into()))
        .title("Welcome to VEX")
        .transparent(true)
        .inner_size(760.0, 600.0)
        .resizable(false)
        .maximizable(false)
        .center()
        .build()?;
    Ok(())
}

/// Closed in any way: the settings are saved, so the next start knows VEX has been here.
pub fn seen(app: &AppHandle) {
    let state = app.state::<crate::AppState>();
    let s = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    state.saver.save(s);
}

#[tauri::command]
pub async fn welcome_open(app: AppHandle) -> Result<(), String> {
    open(&app).map_err(|e| e.to_string())
}

/// The introduction is over, optionally going on to a page of Settings.
#[tauri::command]
pub async fn welcome_done(app: AppHandle, page: Option<String>) -> Result<(), String> {
    if let Some(p) = page {
        crate::open_settings_page(&app, Some(&p)).map_err(|e| e.to_string())?;
    }
    if let Some(w) = app.get_webview_window(WELCOME) {
        w.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_someone_new_is_greeted() {
        let dir = tempfile::tempdir().unwrap();
        assert!(is_new(true, dir.path()));
        assert!(!is_new(false, dir.path()));
        std::fs::write(dir.path().join("launcher-apps.json"), "{}").unwrap();
        assert!(!is_new(true, dir.path()), "used before without changing a setting");
    }
}

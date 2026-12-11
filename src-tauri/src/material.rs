//! Native window material (redesign stage 5): Mica behind VEX's rectangular windows on Windows 11.
//!
//! These windows are created transparent; the page paints its own opaque background until this command reports that
//! Mica is really in place, so Windows 10 (or Mica turned off) looks exactly like a solid window. The island, launcher
//! and capture overlay are not rectangular windows and never get a material.

use tauri::WebviewWindow;

/// Windows that may carry Mica.
const MICA_WINDOWS: &[&str] = &["settings", "hub", "connect"];

/// Apply (or remove) Mica on the calling window. `dark` picks the dark or light Mica tint so it matches VEX's theme,
/// not the Windows one. Returns "mica" when Mica is in place, "solid" otherwise (unsupported Windows, turned off, or
/// a window that does not take a material).
#[tauri::command]
pub fn window_material(window: WebviewWindow, mica: bool, dark: bool) -> &'static str {
    if !MICA_WINDOWS.contains(&window.label()) {
        return "solid";
    }
    apply(&window, mica, dark)
}

#[cfg(windows)]
fn apply(window: &WebviewWindow, mica: bool, dark: bool) -> &'static str {
    if mica {
        match window_vibrancy::apply_mica(window, Some(dark)) {
            Ok(()) => "mica",
            Err(e) => {
                eprintln!("[vex] Mica unavailable: {e}");
                "solid"
            }
        }
    } else {
        let _ = window_vibrancy::clear_mica(window);
        "solid"
    }
}

#[cfg(not(windows))]
fn apply(_window: &WebviewWindow, _mica: bool, _dark: bool) -> &'static str {
    "solid"
}

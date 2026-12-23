//! Native window material (redesign stage 5): Mica behind VEX's rectangular windows on Windows 11.
//!
//! These windows are created transparent; the page paints its own opaque background until this command reports that
//! Mica is really in place, so Windows 10 (or Mica turned off) looks exactly like a solid window. The island, launcher
//! and capture overlay are not rectangular windows and never get a material.

use tauri::WebviewWindow;

/// Windows that may carry Mica.
const MICA_WINDOWS: &[&str] = &["settings", "hub", "connect"];

/// Give the calling window's title bar VEX's theme, and apply (or remove) Mica. `dark` picks the dark or light Mica tint so it matches VEX's theme,
/// not the Windows one. Returns "mica" when Mica is in place, "solid" otherwise (unsupported Windows, turned off, or
/// a window that does not take a material).
#[tauri::command]
pub fn window_material(window: WebviewWindow, mica: bool, dark: bool) -> &'static str {
    #[cfg(windows)]
    title_bar(&window, dark);
    if !MICA_WINDOWS.contains(&window.label()) {
        return "solid";
    }
    apply(&window, mica, dark)
}

/// Windows draws the title bar in its own theme. Not through Tauri's `set_theme`: that also changes what the pages
/// are told the system's theme is.
#[cfg(windows)]
fn title_bar(window: &WebviewWindow, dark: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let Ok(hwnd) = window.hwnd() else { return };
    let on = dark as i32;
    // Windows 10 before 2004 does not know this; its title bar stays as it is.
    let _ = unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const i32 as *const _, 4) };
}

#[cfg(windows)]
fn apply(window: &WebviewWindow, mica: bool, dark: bool) -> &'static str {
    if mica {
        match window_vibrancy::apply_mica(window, Some(dark)) {
            Ok(()) => "mica",
            Err(e) => {
                note!("Mica unavailable: {e}");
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

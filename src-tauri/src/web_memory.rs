//! Pages that are kept loaded while their window is hidden give memory back meanwhile. WebView2 keeps their scripts and
//! events running, so nothing is lost; older WebView2 versions that cannot do this are left alone.

use tauri::WebviewWindow;

#[cfg(windows)]
pub fn rest(window: &WebviewWindow, resting: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL};
    use windows_core::Interface;
    let _ = window.with_webview(move |w| unsafe {
        let level = if resting { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        if let Ok(v) = w.controller().CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
            let _ = v.SetMemoryUsageTargetLevel(level);
        }
    });
}

#[cfg(not(windows))]
pub fn rest(_window: &WebviewWindow, _resting: bool) {}

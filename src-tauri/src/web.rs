//! The WebView2 side of VEX's windows: hidden pages give memory back, and a page whose process has died comes back
//! instead of leaving an empty window.

use tauri::{plugin::TauriPlugin, WebviewWindow, Wry};

/// While its window is hidden a page needs little memory. WebView2 keeps its scripts and events running, so nothing is
/// lost; older WebView2 versions that cannot do this are left alone.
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

/// Watches the process behind every page VEX opens.
pub fn watch() -> TauriPlugin<Wry> {
    let b = tauri::plugin::Builder::new("pages");
    #[cfg(windows)]
    let b = b.on_webview_ready(|w| revive(&w));
    b.build()
}

/// How many times in a row a page is brought back before VEX leaves it: a page that dies at once would do so for ever.
#[cfg(any(windows, test))]
const TRIES: u32 = 4;

/// Whether to bring a page back that has now died, given how long the last one lived.
#[cfg(any(windows, test))]
fn again(tries: &mut u32, lived: std::time::Duration) -> bool {
    if lived > std::time::Duration::from_secs(60) {
        *tries = 0;
    }
    *tries += 1;
    *tries <= TRIES
}

#[cfg(windows)]
fn revive(webview: &tauri::Webview) {
    use std::sync::Mutex;
    use std::time::Instant;
    use tauri::Manager;
    use vex_core::lock::Lock;
    use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED};
    use webview2_com::ProcessFailedEventHandler;

    let label = webview.label().to_string();
    let app = webview.app_handle().clone();
    let life = Mutex::new((0u32, Instant::now()));
    let _ = webview.with_webview(move |w| unsafe {
        let Ok(core) = w.controller().CoreWebView2() else { return };
        let on_failed = ProcessFailedEventHandler::create(Box::new(move |core, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(a) = &args {
                a.ProcessFailedKind(&mut kind)?;
            }
            let come_back = {
                let mut l = life.hold();
                let lived = l.1.elapsed();
                l.1 = Instant::now();
                again(&mut l.0, lived)
            };
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                // Every page is gone with it. The island is always there, so exactly one page asks for the new start.
                if label == crate::ISLAND {
                    note!("the browser part of Windows that draws VEX has ended; starting VEX again: {come_back}");
                    if come_back && crate::began::up_for() > std::time::Duration::from_secs(60) {
                        app.request_restart();
                    }
                }
            } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                note!("the {label} page has ended; bringing it back: {come_back}");
                if label.starts_with("overlay-") {
                    // It covers the whole screen: never leave it there without a page that can close it.
                    let app = app.clone();
                    std::thread::spawn(move || crate::screenshot::give_up(&app));
                } else if let (true, Some(core)) = (come_back, core) {
                    core.Reload()?;
                }
            }
            Ok(())
        }));
        let mut token = Default::default();
        let _ = core.add_ProcessFailed(&on_failed, &mut token);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_page_that_keeps_dying_is_left_alone() {
        let mut tries = 0;
        let short = Duration::from_secs(1);
        assert_eq!((0..6).map(|_| again(&mut tries, short)).collect::<Vec<_>>(), [true, true, true, true, false, false]);
        assert!(again(&mut tries, Duration::from_secs(3600)), "it had been fine for an hour");
    }
}

//! Screenshots: capture, the region-selection overlay, saving, copying and the editor window.
//!
//! The island, the overlay and the editor are all windows of this app; they talk to this file through
//! commands and events. Pixels are captured here (GDI, physical pixels) and stay on this PC: the
//! webview only ever receives a thumbnail or, for the editor, the image the user chose to open.

use vex_core::lock::Lock;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use vex_core::clipboard::image::{decode_png_limit, encode_png, thumbnail, THUMB_EDGE};
use vex_core::clipboard::RawImage;
use vex_core::screenshot::{
    crop, default_dir, encode_as, file_name, format_for_path, from_drag, monitor_at, plan_window_capture, unique_path, windows_on, with_format_extension, History,
    Rect, ShotView, MAX_CAPTURE_PIXELS,
};
use vex_core::screenshot::text::Recognized;
use vex_core::settings::{CaptureMode, ImageFormat, ShotHistory};

use crate::{AppState, ISLAND};

#[cfg(windows)]
use crate::screenshot_windows as platform;
#[cfg(not(windows))]
mod platform {
    //! Screenshots need Windows; everything else reports that plainly.
    use super::*;
    const MSG: &str = "Screenshots are only available on Windows.";
    pub fn capture_rect(_r: &Rect) -> Result<RawImage, String> {
        Err(MSG.into())
    }
    pub fn cursor_pos() -> Option<(i32, i32)> {
        None
    }
    pub fn local_stamp() -> vex_core::screenshot::Stamp {
        vex_core::screenshot::Stamp::from_epoch_ms_utc(super::now_ms())
    }
    pub fn set_excluded(_hwnd: *mut std::ffi::c_void, _excluded: bool) -> bool {
        false
    }
    pub fn active_window_rect() -> Result<Rect, String> {
        Err(MSG.into())
    }
    pub fn window_rects() -> Vec<Rect> {
        Vec::new()
    }
}

const OVERLAY_PREFIX: &str = "overlay-";
const EDITOR: &str = "editor";
/// Reject absurd uploads from the editor (a 40-megapixel PNG is far below this).
const MAX_UPLOAD_BYTES: usize = 160 * 1024 * 1024;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What the selected area is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Screenshot,
    Lens,
}

struct Pending {
    displays: Vec<Frozen>,
    /// The windows that were open, front to back, so one can be picked with a click.
    windows: Vec<Rect>,
    purpose: Purpose,
}

/// One display as it looked the moment the region capture started.
struct Frozen {
    rect: Rect,
    scale: f64,
    image: RawImage,
}

pub struct Shots {
    history: Mutex<History>,
    /// Snapshots held only while the selection overlays are open.
    pending: Mutex<Option<Pending>>,
}

impl Shots {
    pub fn new(mode: ShotHistory, dir: std::path::PathBuf) -> Self {
        let mut h = History::new(mode, dir);
        h.load();
        Self { history: Mutex::new(h), pending: Mutex::new(None) }
    }
    pub fn set_history_mode(&self, mode: ShotHistory) {
        self.history.hold().set_mode(mode);
    }
}

#[derive(Deserialize)]
pub struct ShotSource {
    /// A capture held by VEX…
    id: Option<u64>,
    /// …or an image from the editor (base64 PNG).
    data: Option<String>,
}

fn settings_of(app: &AppHandle) -> vex_core::settings::Screenshot {
    app.state::<AppState>().settings.hold().screenshot.clone()
}

fn monitors(app: &AppHandle) -> Vec<(Rect, f64)> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| (Rect::new(m.position().x, m.position().y, m.size().width, m.size().height), m.scale_factor()))
        .collect()
}

/// Run `f` with the island kept out of the picture. Windows 10 (2004) and later can exclude a window
/// from capture without it flickering; on anything older the island is hidden for a moment instead.
fn without_island<T>(app: &AppHandle, f: impl FnOnce() -> T) -> T {
    let Some(win) = app.get_webview_window(ISLAND) else { return f() };
    #[cfg(windows)]
    let hwnd: Option<*mut std::ffi::c_void> = win.hwnd().ok().map(|h| h.0);
    #[cfg(not(windows))]
    let hwnd: Option<*mut std::ffi::c_void> = None;
    let excluded = hwnd.map(|h| platform::set_excluded(h, true)).unwrap_or(false);
    let hidden = !excluded && win.hide().is_ok();
    // Give the compositor a frame to apply the change before reading the screen.
    std::thread::sleep(Duration::from_millis(if excluded { 70 } else { 140 }));
    let out = f();
    if excluded {
        if let Some(h) = hwnd {
            platform::set_excluded(h, false);
        }
    }
    if hidden {
        let _ = win.show();
    }
    out
}

/// Store a finished capture and tell the island.
pub fn finish(app: &AppHandle, img: RawImage) -> Result<ShotView, String> {
    let png = encode_png(&img)?;
    let thumb = encode_png(&thumbnail(&img, THUMB_EDGE * 2))?;
    let shots = app.state::<Shots>();
    let id = shots.history.hold().add(png, img.width, img.height, &thumb, now_ms());
    let view = shots.history.hold().view(id).ok_or("The screenshot could not be stored.")?;
    let _ = app.emit("screenshot-captured", &view);
    Ok(view)
}

/// Take a screenshot. For `Region` this opens the selection overlays and returns; the capture then
/// completes in `screenshot_region_select`.
pub fn capture(app: &AppHandle, mode: CaptureMode) -> Result<(), String> {
    let result = capture_inner(app, mode);
    if let Err(e) = &result {
        let _ = app.emit("screenshot-error", e);
    }
    result
}

fn capture_inner(app: &AppHandle, mode: CaptureMode) -> Result<(), String> {
    let mons = monitors(app);
    if mons.is_empty() {
        return Err("No display was found.".into());
    }
    let rects: Vec<Rect> = mons.iter().map(|(r, _)| *r).collect();
    match mode {
        CaptureMode::Screen => {
            let (cx, cy) = platform::cursor_pos().unwrap_or((rects[0].x, rects[0].y));
            let i = monitor_at(&rects, cx, cy).unwrap_or(0);
            let img = without_island(app, || platform::capture_rect(&rects[i]))?;
            finish(app, img).map(|_| ())
        }
        CaptureMode::Window => {
            let desktop = rects.iter().skip(1).fold(rects[0], |a, r| a.union(r));
            let window = platform::active_window_rect()?;
            let area = plan_window_capture(&window, &desktop).ok_or("That window has nothing visible to capture.")?;
            let img = without_island(app, || platform::capture_rect(&area))?;
            finish(app, img).map(|_| ())
        }
        CaptureMode::Region => select_region(app, &mons, Purpose::Screenshot),
    }
}

/// Choose an area for VEX Lens to look at.
pub fn select_for_lens(app: &AppHandle) -> Result<(), String> {
    if !app.state::<crate::AppState>().settings.hold().lens.enabled {
        let off = "Lens is switched off in Settings > Lens.";
        let _ = app.emit("screenshot-error", off);
        return Err(off.into());
    }
    let mons = monitors(app);
    // A Lens window that is still open would be in the way of what is behind it.
    if let Some(w) = app.get_webview_window(crate::lens::LENS) {
        let _ = w.hide();
        std::thread::sleep(Duration::from_millis(120));
    }
    let result = if mons.is_empty() { Err("No display was found.".to_string()) } else { select_region(app, &mons, Purpose::Lens) };
    if let Err(e) = &result {
        crate::lens::show_again(app);
        let _ = app.emit("screenshot-error", e);
    }
    result
}

fn select_region(app: &AppHandle, mons: &[(Rect, f64)], purpose: Purpose) -> Result<(), String> {
    // Freeze every display now, so what you select is what you saw when you pressed the shortcut,
    // and the selection overlay can never end up in the picture.
    let windows = platform::window_rects();
    let frozen = without_island(app, || {
        mons.iter()
            .map(|(rect, scale)| platform::capture_rect(rect).map(|image| Frozen { rect: *rect, scale: *scale, image }))
            .collect::<Result<Vec<_>, _>>()
    })?;
    close_overlays(app);
    *app.state::<Shots>().pending.hold() = Some(Pending { displays: frozen, windows, purpose });
    let handle = app.clone();
    // Building windows must not happen on the event-handler thread on Windows.
    std::thread::spawn(move || {
        if let Err(e) = open_overlays(&handle, purpose) {
            *handle.state::<Shots>().pending.hold() = None;
            if purpose == Purpose::Lens {
                crate::lens::show_again(&handle);
            }
            let _ = handle.emit("screenshot-error", e);
        } else if purpose == Purpose::Lens {
            // While the user selects, so that the answer is there right after.
            crate::lens::warm(&handle);
        }
    });
    Ok(())
}

fn open_overlays(app: &AppHandle, purpose: Purpose) -> Result<(), String> {
    let lens = if purpose == Purpose::Lens { "&lens=1" } else { "" };
    let mons = monitors(app);
    // The display with the pointer first: that is where the user is looking, and its overlay gets the keyboard.
    let rects: Vec<Rect> = mons.iter().map(|(r, _)| *r).collect();
    let first = platform::cursor_pos().and_then(|(x, y)| monitor_at(&rects, x, y)).unwrap_or(0);
    let mut order: Vec<usize> = (0..mons.len()).collect();
    order.sort_by_key(|i| *i != first);
    for i in order {
        let rect = rects[i];
        let label = format!("{OVERLAY_PREFIX}{i}");
        let win = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(format!("overlay.html?i={i}{lens}").into()))
            .title("VEX screenshot")
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .visible(false)
            // Only the first may have the keyboard: a new window takes it otherwise.
            .focused(i == first)
            .build()
            .map_err(|e| format!("Could not open the selection overlay: {e}"))?;
        // Place it on its own display in device pixels; a second pass fixes the size Windows may have
        // rescaled when the window crossed a display with different scaling.
        let place = || {
            let _ = win.set_position(PhysicalPosition::new(rect.x, rect.y));
            let _ = win.set_size(PhysicalSize::new(rect.w, rect.h));
        };
        place();
        std::thread::sleep(Duration::from_millis(40));
        place();
        let _ = win.show();
        if i == first {
            let _ = win.set_focus();
        }
    }
    Ok(())
}

/// The overlays are open and nothing has been chosen yet.
pub fn selecting(app: &AppHandle) -> bool {
    app.state::<Shots>().pending.hold().is_some()
}

fn close_overlays(app: &AppHandle) {
    for (label, win) in app.webview_windows() {
        if label.starts_with(OVERLAY_PREFIX) {
            let _ = win.close();
        }
    }
}

// ---------------------------------------------------------------- commands

#[tauri::command]
pub async fn screenshot_capture(app: AppHandle, mode: CaptureMode) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || capture(&app, mode)).await.map_err(|e| e.to_string())?
}

/// A place on one display, in the page's own (CSS) pixels.
#[derive(Serialize)]
pub struct Spot {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// The windows that can be picked with a click on this display, front to back.
#[tauri::command]
pub fn screenshot_windows(shots: State<Shots>, monitor: usize) -> Vec<Spot> {
    let pending = shots.pending.hold();
    let Some((m, all)) = pending.as_ref().and_then(|p| Some((p.displays.get(monitor)?, &p.windows))) else { return Vec::new() };
    let css = |v: f64| v / m.scale;
    windows_on(&m.rect, all)
        .iter()
        .map(|r| Spot { x: css(f64::from(r.x - m.rect.x)), y: css(f64::from(r.y - m.rect.y)), w: css(f64::from(r.w)), h: css(f64::from(r.h)) })
        .collect()
}

/// The overlay reports a finished drag: page (CSS) pixels from its own top-left corner.
#[tauri::command]
pub async fn screenshot_region_select(app: AppHandle, monitor: usize, x0: f64, y0: f64, x1: f64, y1: f64) -> Result<(), String> {
    selected(app, monitor, move |m, _| from_drag(&m.rect, m.scale, x0, y0, x1, y1).ok_or_else(|| "The selection was too small.".into())).await
}

/// One of `screenshot_windows` was clicked.
#[tauri::command]
pub async fn screenshot_region_window(app: AppHandle, monitor: usize, index: usize) -> Result<(), String> {
    selected(app, monitor, move |m, all| windows_on(&m.rect, all).get(index).copied().ok_or_else(|| "That window is no longer there.".into())).await
}

async fn selected(app: AppHandle, monitor: usize, area: impl FnOnce(&Frozen, &[Rect]) -> Result<Rect, String> + Send + 'static) -> Result<(), String> {
    let frozen = app.state::<Shots>().pending.hold().take();
    close_overlays(&app);
    let (handle, for_lens) = (app.clone(), frozen.as_ref().is_some_and(|p| p.purpose == Purpose::Lens));
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let Pending { displays, windows, purpose } = frozen.ok_or("The selection has expired. Press the shortcut again.")?;
        let m = displays.get(monitor).ok_or("That display is no longer available.")?;
        let region = area(m, &windows)?;
        let img = crop(&m.image, (m.rect.x, m.rect.y), &region).ok_or("The selection was outside the screen.")?;
        let screen = (m.rect, m.scale);
        drop(displays);
        match purpose {
            Purpose::Screenshot => finish(&app, img).map(|_| ()),
            Purpose::Lens => crate::lens::show(&app, img, Some((region, screen))),
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    if for_lens && result.is_err() {
        crate::lens::show_again(&handle);
    }
    result
}

#[tauri::command]
pub fn screenshot_region_cancel(app: AppHandle) {
    give_up(&app);
}

/// End the selection without a picture.
pub fn give_up(app: &AppHandle) {
    let given_up = app.state::<Shots>().pending.hold().take();
    close_overlays(app);
    if given_up.is_some_and(|p| p.purpose == Purpose::Lens) {
        crate::lens::show_again(app);
    }
}

#[tauri::command]
pub fn screenshot_list(shots: State<Shots>) -> Vec<ShotView> {
    shots.history.hold().list()
}

/// The full-size image as a PNG data URL (for the editor and quick preview).
#[tauri::command]
pub async fn screenshot_image(shots: State<'_, Shots>, id: u64) -> Result<String, String> {
    let png = shots.history.hold().png(id).ok_or("That screenshot is no longer available.")?;
    Ok(data_url(&png))
}

pub fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(png))
}

#[tauri::command]
pub fn screenshot_delete(shots: State<Shots>, id: u64) {
    shots.history.hold().delete(id);
}

#[tauri::command]
pub fn screenshot_clear(shots: State<Shots>) {
    shots.history.hold().clear();
}

/// A capture from the history, for Lens.
pub fn picture(shots: &Shots, id: u64) -> Result<RawImage, String> {
    load_source(shots, &ShotSource { id: Some(id), data: None }).map(|(img, _)| img)
}

/// Decode what the editor (or the history) hands over into pixels.
fn load_source(shots: &Shots, src: &ShotSource) -> Result<(RawImage, Vec<u8>), String> {
    let png = match (&src.data, src.id) {
        (Some(data), _) => {
            let b64 = data.split_once(',').map(|(_, rest)| rest).unwrap_or(data);
            if b64.len() > MAX_UPLOAD_BYTES * 4 / 3 {
                return Err("That image is too large.".into());
            }
            STANDARD.decode(b64).map_err(|_| "The image data was not valid.".to_string())?
        }
        (None, Some(id)) => shots.history.hold().png(id).ok_or("That screenshot is no longer available.")?,
        (None, None) => return Err("No screenshot was chosen.".into()),
    };
    let img = decode_png_limit(&png, MAX_CAPTURE_PIXELS)?;
    Ok((img, png))
}

#[tauri::command]
pub async fn screenshot_copy(shots: State<'_, Shots>, source: ShotSource) -> Result<(), String> {
    let (img, png) = load_source(&shots, &source)?;
    tauri::async_runtime::spawn_blocking(move || copy_to_clipboard(&img, &png)).await.map_err(|e| e.to_string())?
}

/// Read the text in a picture with Windows' own offline recogniser and put it on the clipboard. Finding no text is an
/// answer (`words` is 0), not an error, and leaves the clipboard alone.
#[tauri::command]
pub async fn screenshot_copy_text(shots: State<'_, Shots>, source: ShotSource) -> Result<Recognized, String> {
    let (img, _) = load_source(&shots, &source)?;
    tauri::async_runtime::spawn_blocking(move || {
        let found = recognize(&img)?;
        if found.words > 0 {
            write_text(&found.text)?;
        }
        Ok(found)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(windows)]
fn write_text(text: &str) -> Result<(), String> {
    use vex_core::clipboard::ClipboardSource;
    crate::clipboard_windows::WindowsClipboard::new().write_text(text)
}

#[cfg(windows)]
pub use crate::ocr_windows::recognize;

#[cfg(not(windows))]
pub fn recognize(_img: &RawImage) -> Result<Recognized, String> {
    Err("Reading text from a picture is only available on Windows.".into())
}

#[cfg(not(windows))]
fn write_text(_text: &str) -> Result<(), String> {
    Err("Copying to the clipboard is only available on Windows.".into())
}

#[cfg(windows)]
pub fn copy_to_clipboard(img: &RawImage, png: &[u8]) -> Result<(), String> {
    use vex_core::clipboard::ClipboardSource;
    crate::clipboard_windows::WindowsClipboard::new().write_image(img, png)
}

#[cfg(not(windows))]
pub fn copy_to_clipboard(_img: &RawImage, _png: &[u8]) -> Result<(), String> {
    Err("Copying to the clipboard is only available on Windows.".into())
}

/// Save to the chosen folder (or ask where). Returns the path written, or `None` if the user cancelled.
#[tauri::command]
pub async fn screenshot_save(app: AppHandle, shots: State<'_, Shots>, source: ShotSource, ask: bool) -> Result<Option<String>, String> {
    let cfg = settings_of(&app);
    let (img, png) = load_source(&shots, &source)?;
    let pictures = app.path().picture_dir().ok().or_else(|| app.path().home_dir().ok());
    let dir = default_dir(&cfg.save_dir, pictures).ok_or("The save folder must be a full path such as C:\\Users\\you\\Pictures. Change it in Settings.")?;
    let name = file_name(&platform::local_stamp(), cfg.format);
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, String> {
        let _ = std::fs::create_dir_all(&dir);
        let (path, format) = if ask {
            let mut dialog = handle
                .dialog()
                .file()
                .set_title("Save screenshot")
                .set_file_name(&name)
                .add_filter("PNG image", &["png"])
                .add_filter("JPEG image", &["jpg", "jpeg"]);
            if dir.is_dir() {
                dialog = dialog.set_directory(&dir);
            }
            let Some(chosen) = dialog.blocking_save_file() else { return Ok(None) };
            let chosen = chosen.into_path().map_err(|e| e.to_string())?;
            let format = format_for_path(&chosen, cfg.format);
            (with_format_extension(&chosen, format), format)
        } else {
            (unique_path(&dir, &name, |p| p.exists()), cfg.format)
        };
        // The editor's PNG is already lossless; only convert when JPEG was asked for.
        let bytes = if format == ImageFormat::Png { png } else { encode_as(&img, format)? };
        std::fs::write(&path, bytes).map_err(|e| format!("Could not save to {}: {e}", path.display()))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Let the user pick the screenshot folder (for Settings). `None` if cancelled.
#[tauri::command]
pub async fn screenshot_pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title("Choose where screenshots are saved").blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

/// Show a saved file in Explorer. Only existing files are accepted.
#[tauri::command]
pub fn screenshot_reveal(path: String) -> Result<(), String> {
    let p = std::path::PathBuf::from(&path);
    if !p.is_file() {
        return Err("That file no longer exists.".into());
    }
    reveal(&p)
}

#[cfg(windows)]
fn reveal(p: &std::path::Path) -> Result<(), String> {
    std::process::Command::new("explorer.exe").arg(format!("/select,{}", p.display())).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn reveal(_p: &std::path::Path) -> Result<(), String> {
    Err("Opening Explorer is only available on Windows.".into())
}

/// Open (or re-use) the editor window on a capture.
#[tauri::command]
pub async fn screenshot_open_editor(app: AppHandle, id: u64) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(EDITOR) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        app.emit_to(EDITOR, "editor-load", id).map_err(|e| e.to_string())?;
        return Ok(());
    }
    WebviewWindowBuilder::new(&app, EDITOR, WebviewUrl::App(format!("editor.html?id={id}").into()))
        .title("VEX Screenshot Editor")
        .inner_size(1120.0, 760.0)
        .min_inner_size(760.0, 520.0)
        .center()
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

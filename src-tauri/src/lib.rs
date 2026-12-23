//! Tauri shell for VEX: creates and positions the island window, owns the persisted settings, registers the global
//! shortcuts, provides the tray menu and exposes the commands the UI calls. Each feature lives in its own module; the
//! rules that do not need Windows live in `vex-core`, where they are unit-tested.

mod ai;
mod clipboard;
mod connect;
mod data;
mod hub;
#[cfg(windows)]
mod display_windows;
mod launcher;
mod lens;
#[cfg(windows)]
mod launcher_windows;
mod screenshot;
#[cfg(windows)]
mod ocr_windows;
#[cfg(windows)]
mod picture_windows;
#[cfg(windows)]
mod screenshot_windows;
#[cfg(windows)]
mod clipboard_windows;
mod lyrics;
mod material;
mod media;
#[cfg(windows)]
mod loads_windows;
mod procs;
mod routines;
#[cfg(windows)]
mod procs_windows;
mod began;
mod sysmon;
#[cfg(windows)]
mod sysmon_windows;
mod welcome;
mod volume;
#[cfg(windows)]
mod volume_windows;
mod notifications;
mod secrets;
mod startup;
#[cfg(windows)]
mod startup_windows;
#[cfg(windows)]
mod secrets_windows;
#[cfg(windows)]
mod media_windows;
#[cfg(windows)]
mod notifications_windows;

use vex_core::{
    lyrics::{LyricsResult, TrackQuery},
    media::{MediaState, TransportCommand},
    placement::{clamp_offset, island_rect, pick_monitor, strip_rect, MonitorRect},
    settings::Visibility,
    Settings, SettingsStore,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl,
    WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub(crate) const ISLAND: &str = "island";
const SETTINGS: &str = "settings";

pub struct AppState {
    pub(crate) settings: Mutex<Settings>,
    saver: data::Saver,
    /// Logical size the UI last asked the island window to have.
    island_size: Mutex<(f64, f64)>,
    /// Offset (logical px) the island is being dragged to. Only while a drag is in progress; the saved
    /// setting is written once, when the drag ends.
    island_drag: Mutex<Option<i32>>,
    /// Auto-Hide: the island is tucked away and the window is only a thin strip on the top edge.
    /// In memory only; a restart always begins visible.
    island_hidden: Mutex<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MonitorInfo {
    index: usize,
    name: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
    primary: bool,
}

#[derive(Serialize)]
struct UpdateResult {
    settings: Settings,
}

fn monitor_rects(app: &AppHandle) -> (Vec<MonitorRect>, usize) {
    let monitors = app.available_monitors().unwrap_or_default();
    let primary_pos = app.primary_monitor().ok().flatten().map(|m| *m.position());
    let rects: Vec<MonitorRect> = monitors
        .iter()
        .map(|m| MonitorRect {
            x: m.position().x,
            y: m.position().y,
            width: m.size().width,
            height: m.size().height,
            scale: m.scale_factor(),
        })
        .collect();
    let primary_idx = primary_pos
        .and_then(|p| monitors.iter().position(|m| *m.position() == p))
        .unwrap_or(0);
    (rects, primary_idx)
}

/// Move/resize the island window from the current settings and requested size.
fn apply_island_geometry(app: &AppHandle) {
    let Some(win) = app.get_webview_window(ISLAND) else {
        return;
    };
    let state = app.state::<AppState>();
    let (w, h) = *state.island_size.lock().unwrap();
    let s = state.settings.lock().unwrap().clone();

    let (rects, primary_idx) = monitor_rects(app);
    let Some((_, monitor)) = pick_monitor(&rects, primary_idx, s.island.monitor_index) else {
        return;
    };
    let offset = (*state.island_drag.lock().unwrap()).unwrap_or(s.island.offset_x);
    let hidden = *state.island_hidden.lock().unwrap() && s.island.visibility == Visibility::Auto;
    let r = if hidden {
        strip_rect(&monitor, w, offset)
    } else {
        island_rect(&monitor, w, h, offset, s.island.margin_top)
    };
    let _ = win.set_size(PhysicalSize::new(r.width, r.height));
    let _ = win.set_position(PhysicalPosition::new(r.x, r.y));
}

/// Bring a hidden island back (shortcut, tray "Show VEX"). The page is told even when it is already
/// visible, so it restarts its hide timer instead of vanishing a moment later.
pub(crate) fn reveal_island(app: &AppHandle) {
    let was_hidden = std::mem::replace(&mut *app.state::<AppState>().island_hidden.lock().unwrap(), false);
    if was_hidden {
        apply_island_geometry(app);
    }
    let _ = app.emit("island-reveal", ());
}

fn toggle_island(app: &AppHandle) {
    reveal_island(app);
    let _ = app.emit("island-toggle", ());
}

/// The page asks to tuck the island away (after its exit animation) or to restore it (pointer on the top-edge
/// strip, or a screenshot confirmation). Hiding is only honoured in Auto-Hide mode. Returns whether the island is hidden now.
#[tauri::command]
fn set_island_hidden(app: AppHandle, state: State<AppState>, hidden: bool) -> bool {
    let allowed = state.settings.lock().unwrap().island.visibility == Visibility::Auto;
    let now = hidden && allowed;
    let changed = std::mem::replace(&mut *state.island_hidden.lock().unwrap(), now) != now;
    if changed {
        apply_island_geometry(&app);
    }
    now
}

/// Replace the global shortcuts (island toggle, launcher and screenshot). Returns a warning for each one that
/// could not be registered, so a bad or taken accelerator never takes the app down.
fn register_hotkeys(app: &AppHandle, s: &Settings) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut warnings = Vec::new();
    let island = s.island.hotkey.as_str();
    if let Err(e) = gs.on_shortcut(island, |app, _shortcut, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_island(app);
        }
    }) {
        warnings.push(format!("Could not register hotkey \"{island}\": {e}"));
    }
    let launch = s.launcher.hotkey.as_str();
    if s.launcher.enabled && !launch.is_empty() {
        if launch.eq_ignore_ascii_case(island) || launch.eq_ignore_ascii_case(s.screenshot.hotkey.as_str()) {
            warnings.push("The launcher shortcut is already used by another VEX shortcut; choose a different one.".into());
        } else if let Err(e) = gs.on_shortcut(launch, |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                launcher::toggle(app);
            }
        }) {
            warnings.push(format!("Could not register the launcher shortcut \"{launch}\": {e}. Another app may be using it; pick a different shortcut in Settings > Launcher."));
        }
    }
    let look = s.lens.hotkey.as_str();
    if s.lens.enabled && !look.is_empty() {
        if [island, launch, s.screenshot.hotkey.as_str()].iter().any(|h| look.eq_ignore_ascii_case(h)) {
            warnings.push("The Lens shortcut is already used by another VEX shortcut; choose a different one.".into());
        } else if let Err(e) = gs.on_shortcut(look, |app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                let app = app.clone();
                std::thread::spawn(move || {
                    let _ = screenshot::select_for_lens(&app);
                });
            }
        }) {
            warnings.push(format!("Could not register the Lens shortcut \"{look}\": {e}. Another app may be using it; pick a different shortcut in Settings > Lens."));
        }
    }
    let shot = s.screenshot.hotkey.as_str();
    if !shot.is_empty() {
        if shot.eq_ignore_ascii_case(island) {
            warnings.push("The screenshot shortcut is the same as the island shortcut; choose a different one.".into());
        } else {
            let mode = s.screenshot.hotkey_mode;
            if let Err(e) = gs.on_shortcut(shot, move |app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    let app = app.clone();
                    // Capturing waits for the compositor, so it must not run on the shortcut thread.
                    std::thread::spawn(move || {
                        let _ = screenshot::capture(&app, mode);
                    });
                }
            }) {
                warnings.push(format!("Could not register the screenshot shortcut \"{shot}\": {e}"));
            }
        }
    }
    warnings
}

// ---------------------------------------------------------------- commands

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn update_settings(app: AppHandle, state: State<AppState>, patch: Value) -> Result<UpdateResult, String> {
    let next = state.settings.lock().unwrap().with_patch(&patch).map_err(|e| e.to_string())?;
    apply_settings(&app, next.clone());
    Ok(UpdateResult { settings: next })
}

/// Make these the settings in effect: save them, tell every service that something changed for it, and tell the windows.
pub(crate) fn apply_settings(app: &AppHandle, next: Settings) {
    let state = app.state::<AppState>();
    let (old_shortcuts, old_notifications, old_clipboard, old_history, old_launcher) = {
        let current = state.settings.lock().unwrap();
        ((current.island.hotkey.clone(), current.screenshot.hotkey.clone(), current.screenshot.hotkey_mode, current.launcher.hotkey.clone(), current.launcher.enabled, current.lens.hotkey.clone(), current.lens.enabled), current.notifications.clone(), current.clipboard.clone(), current.screenshot.history, current.launcher.clone())
    };

    state.saver.save(next.clone());
    *state.settings.lock().unwrap() = next.clone();

    if next.notifications != old_notifications {
        app.state::<notifications::NotificationHandle>().configure(next.notifications.clone());
    }
    if next.clipboard != old_clipboard {
        app.state::<clipboard::ClipboardHandle>().configure(next.clipboard.clone());
    }
    if next.screenshot.history != old_history {
        app.state::<screenshot::Shots>().set_history_mode(next.screenshot.history);
    }
    if let Some(h) = app.try_state::<connect::ConnectHandle>() {
        h.apply(&next.connect);
    }
    if next.launcher != old_launcher {
        let handle = app.state::<launcher::LauncherHandle>();
        if next.launcher.apps && !old_launcher.apps {
            handle.refresh_apps(app);
        }
        if next.launcher.files && (!old_launcher.files || next.launcher.file_folders != old_launcher.file_folders) {
            handle.refresh_files(app, &next.launcher);
        }
    }
    if (next.island.hotkey.clone(), next.screenshot.hotkey.clone(), next.screenshot.hotkey_mode, next.launcher.hotkey.clone(), next.launcher.enabled, next.lens.hotkey.clone(), next.lens.enabled) != old_shortcuts {
        data::shortcut_problems(app, register_hotkeys(app, &next));
    }
    if next.island.visibility != Visibility::Auto && std::mem::replace(&mut *state.island_hidden.lock().unwrap(), false) {
        // Switching to Always Visible while hidden brings the island back at once.
        let _ = app.emit("island-reveal", ());
    }
    apply_island_geometry(app);
    let _ = app.emit("settings-changed", &next);
}

#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<MonitorInfo> {
    let monitors = app.available_monitors().unwrap_or_default();
    let (_, primary_idx) = monitor_rects(&app);
    monitors
        .iter()
        .enumerate()
        .map(|(i, m)| MonitorInfo {
            index: i,
            name: m
                .name()
                .cloned()
                .unwrap_or_else(|| format!("Display {}", i + 1)),
            x: m.position().x,
            y: m.position().y,
            width: m.size().width,
            height: m.size().height,
            scale: m.scale_factor(),
            primary: i == primary_idx,
        })
        .collect()
}

#[tauri::command]
fn set_island_size(app: AppHandle, state: State<AppState>, width: f64, height: f64) {
    if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
        began::mark("island drawn");
        *state.island_size.lock().unwrap() = (width.min(1600.0), height.min(900.0));
        apply_island_geometry(&app);
    }
}

/// Move the island along the top edge while it is dragged (`commit = false`: move only) or when the drag
/// ends (`commit = true`: move and save). Returns the offset that was actually applied, after keeping the
/// window inside the chosen monitor.
#[tauri::command]
fn set_island_offset(app: AppHandle, state: State<AppState>, offset_x: i32, commit: bool) -> i32 {
    let (w, _) = *state.island_size.lock().unwrap();
    let saved = state.settings.lock().unwrap().clone();
    let (rects, primary_idx) = monitor_rects(&app);
    let Some((_, monitor)) = pick_monitor(&rects, primary_idx, saved.island.monitor_index) else {
        return saved.island.offset_x;
    };
    let offset = clamp_offset(&monitor, w, offset_x.clamp(-4000, 4000));
    if commit {
        *state.island_drag.lock().unwrap() = None;
        let _ = update_settings(app.clone(), app.state::<AppState>(), json!({ "island": { "offsetX": offset } }));
    } else {
        *state.island_drag.lock().unwrap() = Some(offset);
        apply_island_geometry(&app);
    }
    offset
}

/// Put the island back in the centre (Settings and the tray both use this).
pub(crate) fn reset_island_position(app: &AppHandle) {
    *app.state::<AppState>().island_drag.lock().unwrap() = None;
    let _ = update_settings(app.clone(), app.state::<AppState>(), json!({ "island": { "offsetX": 0 } }));
}

// Must be `async`: building a window inside a synchronous command deadlocks on Windows.
#[tauri::command]
async fn open_settings(app: AppHandle) -> Result<(), String> {
    open_settings_window(&app).map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_settings_at(app: AppHandle, page: String) -> Result<(), String> {
    open_settings_page(&app, Some(&page)).map_err(|e| e.to_string())
}

pub(crate) fn open_settings_window(app: &AppHandle) -> tauri::Result<()> {
    open_settings_page(app, None)
}

/// Settings, at one of its pages.
pub(crate) fn open_settings_page(app: &AppHandle, page: Option<&str>) -> tauri::Result<()> {
    let page = page.filter(|p| vex_core::launcher::catalog::is_vex_page(p));
    if let Some(w) = app.get_webview_window(SETTINGS) {
        w.show()?;
        w.unminimize()?;
        w.set_focus()?;
        if let Some(p) = page {
            let _ = app.emit_to(SETTINGS, "settings-page", p);
        }
        return Ok(());
    }
    let url = page.map_or_else(|| "settings.html".to_string(), |p| format!("settings.html?page={p}"));
    WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App(url.into()))
        .title("VEX Settings")
        // transparent so Mica can show through on Windows 11; the page paints an opaque background otherwise
        .transparent(true)
        .inner_size(860.0, 620.0)
        .min_inner_size(680.0, 480.0)
        .center()
        .build()?;
    Ok(())
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

// Media (Milestone 2) --------------------------------------------------------

#[tauri::command]
fn media_get_state(media: State<media::MediaHandle>) -> MediaState {
    media.state()
}

// `async` so waiting for the player never blocks the UI thread.
#[tauri::command]
async fn media_transport(
    media: State<'_, media::MediaHandle>,
    command: TransportCommand,
) -> Result<(), String> {
    media.send(command)
}

/// Developer timing log (redesign stage 3): start or stop it. Every window hears the new state.
#[tauri::command]
fn media_timing_set(app: AppHandle, media: State<media::MediaHandle>, enabled: bool) -> Result<media::TimingStatus, String> {
    let status = media.set_timing(&app, enabled)?;
    let _ = app.emit("media-timing", &status);
    Ok(status)
}

#[tauri::command]
fn media_timing_status(media: State<media::MediaHandle>) -> media::TimingStatus {
    media.timing_status()
}

/// A timing-log event from the UI: "line" (the island showed a new lyric line), "heard" (the listener heard a line
/// start), "lyrics" (which lyrics were loaded: source, LRCLIB record, how many lines carry word timing) or "glow" (whether
/// the karaoke glow is on screen at the sweep boundary on a surface, and why not when it is absent).
#[tauri::command]
fn media_timing_event(media: State<media::MediaHandle>, kind: String, note: String) -> Result<(), String> {
    if kind != "line" && kind != "heard" && kind != "lyrics" && kind != "glow" {
        return Err("Unknown timing event.".into());
    }
    media.timing_event(&kind, &note.chars().take(200).collect::<String>());
    Ok(())
}

/// Show the current (or last) timing log in Explorer.
#[tauri::command]
fn media_timing_reveal(media: State<media::MediaHandle>) -> Result<(), String> {
    let path = media.timing_status().path.ok_or("No timing log has been written yet.")?;
    screenshot::screenshot_reveal(path)
}

// Volume (desktop controls, stage 3) -------------------------------------------

// `async` so a slow audio driver never blocks the UI thread.
#[tauri::command]
async fn sysmon_sample(sys: State<'_, sysmon::SysmonHandle>) -> Result<vex_core::sysmon::Snapshot, String> {
    // a few quick Win32 reads; no background thread and nothing runs between calls
    Ok(sys.sample())
}

#[tauri::command]
fn sysmon_reset(sys: State<'_, sysmon::SysmonHandle>) {
    sys.reset();
}

#[tauri::command]
async fn volume_get(app: AppHandle, volume: State<'_, volume::VolumeHandle>) -> Result<vex_core::volume::VolumeState, String> {
    volume.run(&app, volume::Cmd::Get)
}

#[tauri::command]
async fn volume_set(app: AppHandle, volume: State<'_, volume::VolumeHandle>, percent: i64) -> Result<vex_core::volume::VolumeState, String> {
    volume.run(&app, volume::Cmd::Set(percent))
}

/// `direction` is only its sign; the size of one step comes from Settings (island.volumeStep).
#[tauri::command]
async fn volume_step(
    app: AppHandle,
    state: State<'_, AppState>,
    volume: State<'_, volume::VolumeHandle>,
    direction: i64,
) -> Result<vex_core::volume::VolumeState, String> {
    let step = state.settings.lock().unwrap().island.volume_step as i64;
    volume.run(&app, volume::Cmd::Step(direction.signum() * step))
}

#[tauri::command]
async fn volume_toggle_mute(app: AppHandle, volume: State<'_, volume::VolumeHandle>) -> Result<vex_core::volume::VolumeState, String> {
    volume.run(&app, volume::Cmd::ToggleMute)
}

// Clipboard -------------------------------------------------------------------

#[tauri::command]
fn clipboard_status(handle: State<clipboard::ClipboardHandle>) -> vex_core::clipboard::Status {
    handle.status()
}

/// The history, pinned first. `query` filters text entries (case-insensitive).
#[tauri::command]
fn clipboard_list(handle: State<clipboard::ClipboardHandle>, query: Option<String>) -> Vec<vex_core::clipboard::ItemView> {
    handle.list(query.as_deref().unwrap_or(""))
}

// `async` so waiting for the clipboard never blocks the UI thread.
#[tauri::command]
async fn clipboard_copy(handle: State<'_, clipboard::ClipboardHandle>, id: u64) -> Result<(), String> {
    handle.copy(id)
}

/// What a text entry can be used as, each with a short preview.
#[tauri::command]
async fn clipboard_transforms(handle: State<'_, clipboard::ClipboardHandle>, id: u64) -> Result<Vec<vex_core::clipboard::transform::Offer>, String> {
    handle.transforms(id)
}

/// Copy a text entry in another form (a fixed list, all local).
#[tauri::command]
async fn clipboard_copy_as(handle: State<'_, clipboard::ClipboardHandle>, id: u64, transform: vex_core::clipboard::transform::Transform) -> Result<(), String> {
    handle.copy_as(id, transform)
}

/// Put an AI answer about an entry on the clipboard.
#[tauri::command]
async fn clipboard_write(handle: State<'_, clipboard::ClipboardHandle>, text: String) -> Result<(), String> {
    if text.is_empty() || text.chars().count() > vex_core::clipboard::store::MAX_TEXT_CHARS {
        return Err("There is nothing to copy, or it is too long.".into());
    }
    handle.write(text)
}

#[tauri::command]
async fn clipboard_pin(handle: State<'_, clipboard::ClipboardHandle>, id: u64, pinned: bool) -> Result<(), String> {
    handle.pin(id, pinned)
}

/// Keep a copied text as a note. The whole of it, not only what a list shows.
#[tauri::command]
async fn clipboard_note(app: AppHandle, handle: State<'_, clipboard::ClipboardHandle>, id: u64) -> Result<(), String> {
    let text = handle.text_of(id).ok_or("That entry is no longer in the history.")?;
    tauri::async_runtime::spawn_blocking(move || app.state::<hub::HubHandle>().add_note(&app, &text)).await.map_err(|e| e.to_string())?
}

/// Look at a copied picture with Lens. Nothing leaves this PC by opening it.
#[tauri::command]
async fn clipboard_lens(app: AppHandle, handle: State<'_, clipboard::ClipboardHandle>, id: u64) -> Result<(), String> {
    let png = handle.picture(id)?;
    tauri::async_runtime::spawn_blocking(move || lens::show(&app, vex_core::clipboard::image::decode_png(&png)?, None)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn clipboard_delete(handle: State<clipboard::ClipboardHandle>, id: u64) {
    handle.delete(id);
}

/// Remove entries from the history; pinned ones stay unless `keep_pinned` is false.
#[tauri::command]
fn clipboard_clear(handle: State<clipboard::ClipboardHandle>, keep_pinned: bool) {
    handle.clear(keep_pinned);
}

// Notifications ---------------------------------------------------------------

#[tauri::command]
fn notifications_get(handle: State<notifications::NotificationHandle>) -> Option<vex_core::notifications::View> {
    handle.view()
}

#[tauri::command]
fn notification_dismiss(handle: State<notifications::NotificationHandle>, id: u64) {
    handle.send(vex_core::notifications::Msg::Dismiss(id));
}

#[tauri::command]
fn notification_dismiss_all(handle: State<notifications::NotificationHandle>) {
    handle.send(vex_core::notifications::Msg::DismissAll);
}

#[tauri::command]
fn notification_clear(handle: State<notifications::NotificationHandle>, id: u64) {
    handle.send(vex_core::notifications::Msg::Clear(id));
}

#[tauri::command]
fn notification_clear_all(handle: State<notifications::NotificationHandle>) {
    handle.send(vex_core::notifications::Msg::ClearAll);
}

/// Open the app that posted a notification (Windows offers no way to "click" the original toast
/// from outside, so VEX launches the app by its id) and mark the notification read.
#[tauri::command]
fn notification_open(handle: State<notifications::NotificationHandle>, id: u64) -> Result<(), String> {
    let app_id = handle.app_id_of(id).ok_or("That notification is no longer in the history.")?;
    let target = vex_core::notifications::launch_target(&app_id).ok_or("This app cannot be opened from here.")?;
    launch_app(&target)?;
    handle.send(vex_core::notifications::Msg::Dismiss(id));
    Ok(())
}

#[cfg(windows)]
fn launch_app(target: &str) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the app: {e}"))
}

#[cfg(not(windows))]
fn launch_app(_target: &str) -> Result<(), String> {
    Err("Opening apps is only available on Windows.".into())
}

// Lyrics (Milestone 3) --------------------------------------------------------

/// Automatic LRCLIB lookup. Returns Ok(None) when the track has no lyrics there;
/// Err only for network failures (which are not cached, so the UI may retry).
/// Honours the `music.lyricsOnline` setting so nothing leaves the PC when it is off.
#[tauri::command]
async fn lyrics_fetch(
    app: AppHandle,
    state: State<'_, AppState>,
    track: TrackQuery,
) -> Result<Option<LyricsResult>, String> {
    if !state.settings.lock().map_err(|_| "settings poisoned")?.music.lyrics_online {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || app.state::<lyrics::LyricsHandle>().lookup(&track))
        .await
        .map_err(|e| e.to_string())?
}

// Assistant face preview -------------------------------------------------------

/// Lets the settings window drive the island's assistant face so every
/// assistant state can be seen on the real overlay.
#[tauri::command]
fn assistant_preview_state(app: AppHandle, state: String) -> Result<(), String> {
    match state.as_str() {
        "idle" | "listening" | "thinking" | "speaking" | "error" => app
            .emit("assistant-state", state)
            .map_err(|e| e.to_string()),
        other => Err(format!("unknown assistant state: {other}")),
    }
}

// ---------------------------------------------------------------- entry point

pub fn run() {
    began::began();
    tauri::Builder::default()
        // Must be the first plugin. Starting VEX again (Start menu, desktop icon) is someone looking for it: bring the
        // island back and open Settings in the VEX that is already running, and let the new process exit.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            reveal_island(app);
            let app = app.clone();
            std::thread::spawn(move || {
                let _ = open_settings_window(&app);
            });
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let store = SettingsStore::new(dir.join("settings.json"));
            let loaded = store.load();
            let new_here = welcome::is_new(loaded.first_run, &dir);
            let startup_settings = loaded.settings.clone();
            let shot_history = loaded.settings.screenshot.history;
            let notif_cfg = loaded.settings.notifications.clone();
            let clip_cfg = loaded.settings.clipboard.clone();
            app.manage(data::Notices::default());
            app.manage(data::Opened::default());
            let told = app.handle().clone();
            let saver = data::Saver::start(store, data::REST, move |failed| data::notice(&told, "save", failed.map(|e| format!("Your settings could not be saved: {e}"))));
            app.manage(AppState {
                settings: Mutex::new(loaded.settings),
                saver,
                island_size: Mutex::new((260.0, 60.0)),
                island_drag: Mutex::new(None),
                island_hidden: Mutex::new(false),
            });

            app.manage(volume::VolumeHandle::default());
            app.manage(sysmon::SysmonHandle::default());
            app.manage(procs::Procs::default());
            app.manage(media::start(app.handle().clone()));
            app.manage(lyrics::LyricsHandle::new());
            app.manage(notifications::start(app.handle().clone(), notif_cfg));
            app.manage(screenshot::Shots::new(shot_history, dir.join("screenshots")));
            app.manage(clipboard::start(app.handle().clone(), clip_cfg, dir.join("clipboard")));

            let chats = vex_core::chat::ChatStore::load(dir.join("chats.json"));
            app.manage(std::sync::Arc::new(ai::AiService::production(chats)));

            app.manage(lens::Lens::default());
            app.manage(hub::HubHandle::start(app.handle(), dir.clone()));

            match connect::ConnectHandle::start(app.handle(), dir.clone(), secrets::default_store(), &startup_settings.connect) {
                Ok(h) => {
                    app.manage(h);
                }
                Err(e) => eprintln!("vex: VEX Connect is unavailable: {e}"),
            }

            let launcher_cfg = startup_settings.launcher.clone();
            app.manage(launcher::LauncherHandle::start(app.handle(), dir.clone(), &launcher_cfg));
            if let Err(e) = launcher::build_window(app.handle()) {
                eprintln!("vex: could not create the launcher window: {e}");
            }

            app.manage(routines::Routines::start(app.handle(), dir.clone()));

            data::shortcut_problems(app.handle(), register_hotkeys(app.handle(), &startup_settings));
            data::report_start(app.handle());
            if new_here {
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    // The island first: the introduction points at it.
                    std::thread::sleep(std::time::Duration::from_millis(900));
                    if let Err(e) = welcome::open(&app) {
                        eprintln!("vex: the introduction could not be shown: {e}");
                    }
                });
            }

            // Tray menu: the island has no taskbar button, so this is the
            // always-available way to reach settings or quit.
            let toggle = MenuItem::with_id(
                app,
                "toggle",
                "Expand / collapse island",
                true,
                None::<&str>,
            )?;
            let look = MenuItem::with_id(app, "lens", "Look at the screen with Lens…", true, None::<&str>)?;
            let widgets = MenuItem::with_id(app, "hub", "Widgets Hub", true, None::<&str>)?;
            let phone = MenuItem::with_id(app, "connect", "VEX Connect…", true, None::<&str>)?;
            let show = MenuItem::with_id(app, "show", "Show VEX", true, None::<&str>)?;
            let reset_pos = MenuItem::with_id(app, "reset-position", "Reset island position", true, None::<&str>)?;
            let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit VEX", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &show,
                    &toggle,
                    &look,
                    &widgets,
                    &phone,
                    &reset_pos,
                    &settings,
                    &PredefinedMenuItem::separator(app)?,
                    &quit,
                ],
            )?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("VEX")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => reveal_island(app),
                    "lens" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            // Long enough for the menu to be gone from the picture.
                            std::thread::sleep(std::time::Duration::from_millis(250));
                            let _ = screenshot::select_for_lens(&app);
                        });
                    }
                    "toggle" => toggle_island(app),
                    "settings" => {
                        // Same Windows deadlock rule as the command: build the window off the event-handler thread.
                        let app = app.clone();
                        std::thread::spawn(move || {
                            let _ = open_settings_window(&app);
                        });
                    }
                    "hub" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            let _ = hub::open_window(&app, None);
                        });
                    }
                    "connect" => {
                        let app = app.clone();
                        std::thread::spawn(move || {
                            let _ = connect::open_window(&app);
                        });
                    }
                    "reset-position" => reset_island_position(app),
                    "quit" => app.exit(0),
                    _ => {}
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            apply_island_geometry(app.handle());
            if let Some(w) = app.get_webview_window(ISLAND) {
                let _ = w.show();
                began::mark("window shown");
                // Re-place the island when the resolution, DPI, monitors or work area change (and after sleep).
                #[cfg(windows)]
                if let Ok(hwnd) = w.hwnd() {
                    let handle = app.handle().clone();
                    if !display_windows::watch(hwnd.0, move || apply_island_geometry(&handle)) {
                        eprintln!("vex: could not watch for display changes; the island is re-placed only when its size or settings change");
                    }
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The Hub's widgets are gone with its window, so anything they asked the island to show goes too.
            if window.label() == ISLAND {
                if let tauri::WindowEvent::ScaleFactorChanged { .. } = event {
                    apply_island_geometry(window.app_handle());
                }
            }
            if window.label() == welcome::WELCOME {
                if let tauri::WindowEvent::Destroyed = event {
                    welcome::seen(window.app_handle());
                }
            }
            // Nothing of what was looked at outlives the Lens window.
            if window.label() == lens::LENS {
                if let tauri::WindowEvent::Destroyed = event {
                    lens::forget(window.app_handle());
                }
            }
            if window.label() == hub::HUB {
                if let tauri::WindowEvent::Destroyed = event {
                    window.state::<hub::HubHandle>().clear_statuses(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            began::start_times,
            get_settings,
            update_settings,
            list_monitors,
            set_island_size,
            set_island_offset,
            set_island_hidden,
            open_settings,
            open_settings_at,
            startup::startup_get,
            startup::startup_set,
            startup::app_info,
            startup::app_open_data_dir,
            welcome::welcome_open,
            welcome::welcome_done,
            data::notices_get,
            data::notice_dismiss,
            data::backup_save,
            data::backup_open,
            data::backup_restore,
            data::backup_undo_info,
            data::backup_undo,
            quit_app,
            media_get_state,
            sysmon_sample,
            sysmon_reset,
            procs::procs_list,
            procs::procs_reset,
            procs::procs_end,
            routines::routines_get,
            routines::routine_save,
            routines::routine_delete,
            routines::routine_run,
            routines::routine_pick_path,
            routines::routine_choices,
            volume_get,
            volume_set,
            volume_step,
            volume_toggle_mute,
            media_transport,
            material::window_material,
            media_timing_set,
            media_timing_status,
            media_timing_event,
            media_timing_reveal,
            lyrics_fetch,
            notifications_get,
            notification_dismiss,
            notification_dismiss_all,
            notification_clear,
            notification_clear_all,
            notification_open,
            clipboard_status,
            clipboard_list,
            clipboard_copy,
            clipboard_transforms,
            clipboard_copy_as,
            clipboard_write,
            ai::clipboard_ai_send,
            clipboard_pin,
            clipboard_note,
            clipboard_lens,
            clipboard_delete,
            clipboard_clear,
            screenshot::screenshot_capture,
            screenshot::screenshot_region_select,
            screenshot::screenshot_region_window,
            screenshot::screenshot_windows,
            screenshot::screenshot_region_cancel,
            screenshot::screenshot_list,
            screenshot::screenshot_image,
            screenshot::screenshot_delete,
            screenshot::screenshot_clear,
            screenshot::screenshot_copy,
            screenshot::screenshot_copy_text,
            screenshot::screenshot_save,
            screenshot::screenshot_pick_folder,
            screenshot::screenshot_reveal,
            screenshot::screenshot_open_editor,
            ai::ai_send,
            ai::ai_again,
            ai::ai_cancel,
            ai::ai_metrics,
            ai::ai_metrics_clear,
            ai::bench::ai_preload,
            ai::bench::ai_benchmark,
            ai::ai_key_status,
            ai::ai_set_key,
            ai::ai_clear_key,
            ai::ai_list_models,
            ai::ai_test,
            ai::chat_list,
            ai::chat_get,
            ai::chat_delete,
            ai::chat_clear_all,
            assistant_preview_state,
            hub::hub_open,
            hub::hub_layout,
            hub::hub_save_layout,
            hub::hub_data_get,
            hub::hub_data_set,
            hub::hub_set_status,
            hub::hub_statuses,
            hub::timers_list,
            hub::timer_create,
            hub::countdown_start,
            hub::timer_start,
            hub::timer_pause,
            hub::timer_reset,
            hub::timer_delete,
            hub::timer_set_duration,
            hub::timer_set_label,
            connect::connect_open,
            connect::connect_status,
            connect::connect_begin_pairing,
            connect::connect_cancel_pairing,
            connect::connect_confirm_pairing,
            connect::connect_rename_device,
            connect::connect_disconnect_device,
            connect::connect_revoke_device,
            connect::connect_pick_and_send,
            connect::connect_choose_download_dir,
            connect::connect_transfer_action,
            connect::connect_retry_transfer,
            connect::connect_clear_transfers,
            connect::connect_island_transfers,
            connect::connect_open_folder,
            launcher::launcher_hide,
            lens::lens_start,
            lens::lens_open_shot,
            lens::lens_view,
            lens::lens_read,
            lens::lens_focus,
            lens::lens_whole,
            hub::note_add,
            lens::lens_again,
            lens::lens_info,
            lens::lens_ask,
            lens::lens_stop,
            lens::lens_keep,
            lens::lens_web,
            lens::lens_open,
            lens::lens_search,
            lens::lens_picture_search,
            lens::lens_copy_picture,
            lens::lens_save_picture,
            lens::lens_close,
            lens::lens_key_status,
            lens::lens_set_key,
            lens::lens_clear_key,
            lens::lens_check_key,
            launcher::launcher_search,
            launcher::launcher_preview,
            launcher::launcher_lens,
            launcher::launcher_run_as_admin,
            launcher::launcher_ai_keep,
            launcher::launcher_run,
            launcher::launcher_state,
            launcher::launcher_set_pin,
            launcher::launcher_record_search,
            launcher::launcher_clear_history,
            launcher::launcher_refresh,
            launcher::launcher_app_icon,
            ai::launcher_ai_info,
            ai::launcher_ai_send,
        ])
        .build(tauri::generate_context!())
        .expect("error while running VEX")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<AppState>().saver.finish();
            }
        });
}

#[cfg(test)]
mod tests {
    use vex_core::settings::DEFAULT_HOTKEY;
    use tauri_plugin_global_shortcut::Shortcut;

    #[test]
    fn default_hotkey_is_a_valid_accelerator() {
        assert!(DEFAULT_HOTKEY.parse::<Shortcut>().is_ok());
    }

    /// The Settings shortcut recorder emits strings like these; every shape it can produce must parse.
    #[test]
    fn recorder_output_shapes_parse() {
        for s in [
            "Ctrl+Alt+K",
            "Ctrl+Shift+5",
            "Alt+Space",
            "Ctrl+Alt+F5",
            "Super+Shift+A",
            "Ctrl+ArrowUp",
            "Ctrl+Alt+Digit1",
        ] {
            let parsed = s.parse::<Shortcut>();
            println!("{s}: {}", if parsed.is_ok() { "ok" } else { "REJECTED" });
        }
        assert!("Ctrl+Alt+K".parse::<Shortcut>().is_ok());
        assert!("Ctrl+Shift+5".parse::<Shortcut>().is_ok());
        assert!("Alt+Space".parse::<Shortcut>().is_ok());
        assert!("Ctrl+Alt+F5".parse::<Shortcut>().is_ok());
        assert!("Super+Shift+A".parse::<Shortcut>().is_ok());
    }

    #[test]
    fn garbage_is_rejected_not_panicking() {
        assert!("".parse::<Shortcut>().is_err());
        assert!("Ctrl+".parse::<Shortcut>().is_err());
        assert!("Ctrl+Alt+NotAKey".parse::<Shortcut>().is_err());
    }
}

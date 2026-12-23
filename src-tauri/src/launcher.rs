//! Quick Launcher shell: the window, the caches and the IPC commands.
//!
//! What lives where:
//! * `vex_core::launcher` decides what the results are (`search`), checks what may run (`validate`)
//!   and persists pins/recents/history (`store`).
//! * `launcher_windows` knows how to discover and start Windows apps (compiled on Windows only).
//! * This file glues them together. Searching only reads in-memory caches; discovery and file
//!   scanning happen on background threads and are never triggered by a keystroke.
//!
//! The launcher window is built once at startup (hidden) and then shown and hidden, so opening it is
//! a `show()` and a state reset in the page, not a page load.

use vex_core::lock::Lock;
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use vex_core::{
    launcher::{
        commands::{format_duration, Action, KnownFolder},
        files::{self, FileEntry, ScanLimits},
        search::{self, ClipEntry, Filter, Inputs, Row, Target},
        catalog::{Control, Look, Shot},
        store::{self, LauncherState, Recent, Remembered},
        AppEntry, AppKind,
    },
    media::TransportCommand,
    settings::{CaptureMode, Launcher as LauncherSettings},
};

use crate::AppState;

#[cfg(windows)]
use crate::launcher_windows as sys;
#[cfg(not(windows))]
mod sys {
    //! Discovery and launching only exist on Windows; elsewhere the launcher simply has no apps.
    use super::AppEntry;
    pub fn discover_apps() -> Vec<AppEntry> {
        Vec::new()
    }
    pub fn launch_app(_app: &AppEntry) -> Result<(), String> {
        Err("Starting apps is only available on Windows.".into())
    }
    pub fn open_path(_p: &std::path::Path) -> Result<(), String> {
        Err("Opening files is only available on Windows.".into())
    }
    pub fn reveal(_p: &std::path::Path) -> Result<(), String> {
        Err("Opening Explorer is only available on Windows.".into())
    }
    pub fn open_url(_u: &str) -> Result<(), String> {
        Err("Opening the browser is only available on Windows.".into())
    }
    pub fn open_windows_settings() -> Result<(), String> {
        Err("Windows Settings is only available on Windows.".into())
    }
    pub fn open_settings_page(_id: &str) -> Result<(), String> {
        Err("Windows Settings is only available on Windows.".into())
    }
    pub fn lock() -> Result<(), String> {
        Err("Locking is only available on Windows.".into())
    }
    pub fn recent_files() -> Vec<super::FileEntry> {
        Vec::new()
    }
    pub fn shell_image(_name: &std::ffi::OsStr, _edge: i32, _thumbnail: bool) -> Option<vex_core::clipboard::RawImage> {
        None
    }
    pub fn run_as_admin(_app: &AppEntry) -> Result<(), String> {
        Err("Starting apps is only available on Windows.".into())
    }
    pub struct Quietly(());
    impl Quietly {
        pub fn begin() -> Self {
            Self(())
        }
    }
    pub fn app_icon(_app: &super::AppEntry) -> Option<String> {
        None
    }
}

pub const LAUNCHER: &str = "launcher";
const WIDTH: f64 = 820.0;
const HEIGHT: f64 = 560.0;
/// The first file index is made this long after VEX starts, so the first search already has it and signing in stays quick.
const WARM_UP: Duration = Duration::from_secs(40);
/// App discovery older than this is refreshed (in the background) when the launcher opens.
const APPS_STALE: Duration = Duration::from_secs(10 * 60);
const FILES_STALE: Duration = Duration::from_secs(10 * 60);
/// Never trust an on-disk app list older than a day.
const APPS_DISK_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Default)]
struct FileCache {
    entries: Vec<FileEntry>,
    updated: Option<u64>,
    unreadable: usize,
    truncated: bool,
}

struct Inner {
    state_path: PathBuf,
    apps_path: PathBuf,
    state: Mutex<LauncherState>,
    apps: Mutex<Vec<AppEntry>>,
    apps_updated: Mutex<Option<u64>>,
    apps_ready: AtomicBool,
    apps_refreshing: AtomicBool,
    files: Mutex<FileCache>,
    files_refreshing: AtomicBool,
    recent_files: Mutex<Vec<FileEntry>>,
    /// Icons already looked up (None = tried, none available), keyed by app id.
    icons: Mutex<HashMap<String, Option<String>>>,
}

#[derive(Clone)]
pub struct LauncherHandle {
    inner: Arc<Inner>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AppsDisk {
    updated: u64,
    apps: Vec<AppEntry>,
}

impl LauncherHandle {
    pub fn start(app: &AppHandle, dir: PathBuf, settings: &LauncherSettings) -> Self {
        let state_path = dir.join("launcher.json");
        let apps_path = dir.join("launcher-apps.json");
        let state = store::load(&state_path);

        let (apps, updated) = match std::fs::read_to_string(&apps_path).ok().and_then(|t| serde_json::from_str::<AppsDisk>(&t).ok()) {
            Some(d) => (d.apps, Some(d.updated)),
            None => (Vec::new(), None),
        };
        let ready = updated.is_some();
        let handle = Self {
            inner: Arc::new(Inner {
                state_path,
                apps_path,
                state: Mutex::new(state),
                apps: Mutex::new(apps),
                apps_updated: Mutex::new(updated),
                apps_ready: AtomicBool::new(ready),
                apps_refreshing: AtomicBool::new(false),
                files: Mutex::new(FileCache::default()),
                files_refreshing: AtomicBool::new(false),
                recent_files: Mutex::default(),
                icons: Mutex::new(HashMap::new()),
            }),
        };
        let age = updated.map(|u| unix_now().saturating_sub(u)).unwrap_or(u64::MAX);
        if settings.enabled && settings.apps && age > APPS_DISK_MAX_AGE.as_secs() {
            handle.refresh_apps(app);
        }
        let (me, app) = (handle.clone(), app.clone());
        std::thread::spawn(move || {
            std::thread::sleep(WARM_UP);
            let s = launcher_settings(&app);
            if s.enabled {
                me.ensure_fresh(&app, &s);
            }
        });
        handle
    }

    fn ensure_fresh(&self, app: &AppHandle, s: &LauncherSettings) {
        if s.apps {
            let age = self.inner.apps_updated.hold().map(|u| unix_now().saturating_sub(u)).unwrap_or(u64::MAX);
            if age > APPS_STALE.as_secs() {
                self.refresh_apps(app);
            }
        }
        if s.files {
            self.refresh_recent(app);
            let age = self.inner.files.hold().updated.map(|u| unix_now().saturating_sub(u)).unwrap_or(u64::MAX);
            if age > FILES_STALE.as_secs() {
                self.refresh_files(app, s);
            }
        }
    }

    pub fn refresh_apps(&self, app: &AppHandle) {
        if self.inner.apps_refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let inner = self.inner.clone();
        let app = app.clone();
        let spawned = std::thread::Builder::new().name("vex-launcher-apps".into()).spawn(move || {
            let found = sys::discover_apps();
            // An empty result (PowerShell failed, no Start Menu) must not wipe a good list.
            if !found.is_empty() {
                let now = unix_now();
                *inner.apps.hold() = found.clone();
                *inner.apps_updated.hold() = Some(now);
                inner.apps_ready.store(true, Ordering::SeqCst);
                if let Ok(text) = serde_json::to_string(&AppsDisk { updated: now, apps: found }) {
                    let tmp = inner.apps_path.with_extension("json.tmp");
                    if let Some(parent) = inner.apps_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::write(&tmp, text).is_ok() {
                        let _ = std::fs::rename(&tmp, &inner.apps_path);
                    }
                }
            } else {
                // Try again later rather than every time the launcher opens.
                *inner.apps_updated.hold() = Some(unix_now());
                inner.apps_ready.store(true, Ordering::SeqCst);
            }
            inner.apps_refreshing.store(false, Ordering::SeqCst);
            let _ = app.emit_to(LAUNCHER, "launcher-index", ());
        });
        if spawned.is_err() {
            self.inner.apps_refreshing.store(false, Ordering::SeqCst);
        }
    }

    /// Windows' own list of documents opened lately. Small, so it is read every time the launcher opens.
    fn refresh_recent(&self, app: &AppHandle) {
        let (inner, app) = (self.inner.clone(), app.clone());
        std::thread::spawn(move || {
            let mut found = sys::recent_files();
            found.retain(|f| !is_runnable(Path::new(&f.path)));
            let mut cache = inner.recent_files.hold();
            if *cache != found {
                *cache = found;
                drop(cache);
                let _ = app.emit_to(LAUNCHER, "launcher-index", ());
            }
        });
    }

    pub fn refresh_files(&self, app: &AppHandle, s: &LauncherSettings) {
        if self.inner.files_refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let roots = scope_roots(app, s);
        let inner = self.inner.clone();
        let app = app.clone();
        let spawned = std::thread::Builder::new().name("vex-launcher-files".into()).spawn(move || {
            let _quiet = sys::Quietly::begin();
            let report = files::scan(&roots, ScanLimits::default());
            {
                let mut cache = inner.files.hold();
                cache.entries = report.entries;
                cache.unreadable = report.unreadable;
                cache.truncated = report.truncated;
                cache.updated = Some(unix_now());
            }
            inner.files_refreshing.store(false, Ordering::SeqCst);
            let _ = app.emit_to(LAUNCHER, "launcher-index", ());
        });
        if spawned.is_err() {
            self.inner.files_refreshing.store(false, Ordering::SeqCst);
        }
    }

    /// The installed apps, and whether the list is still being made. Routines need it even with the launcher switched off.
    pub fn apps(&self, app: &AppHandle) -> (Vec<AppEntry>, bool) {
        let list = self.inner.apps.hold().clone();
        if list.is_empty() {
            self.refresh_apps(app);
        }
        (list, self.inner.apps_refreshing.load(Ordering::SeqCst))
    }

    /// Open an installed app by its id. Only what VEX itself found installed can be opened this way.
    pub fn open_app(&self, app: &AppHandle, id: &str) -> Result<(), String> {
        let find = || self.inner.apps.hold().iter().find(|a| a.id == id).cloned();
        let mut entry = find();
        if entry.is_none() {
            // Right after signing in the list may not exist yet.
            self.refresh_apps(app);
            for _ in 0..100 {
                std::thread::sleep(Duration::from_millis(200));
                if !self.inner.apps_refreshing.load(Ordering::SeqCst) {
                    break;
                }
            }
            entry = find();
        }
        sys::launch_app(&entry.ok_or("this app is no longer installed")?)
    }

    pub fn export_pins(&self) -> Vec<Remembered> {
        self.inner.state.hold().pins.clone()
    }

    pub fn import_pins(&self, app: &AppHandle, pins: Vec<Remembered>) -> Result<(), String> {
        {
            let mut s = self.inner.state.hold();
            s.pins = pins;
            s.sanitize();
        }
        self.save_state();
        let _ = app.emit("launcher-index", ());
        Ok(())
    }

    fn save_state(&self) {
        let state = self.inner.state.hold().clone();
        if let Err(e) = store::save(&self.inner.state_path, &state) {
            note!("launcher state could not be saved: {e}");
        }
    }
}

/// The folders the file index covers: the user's choice, or the standard user folders.
fn scope_roots(app: &AppHandle, s: &LauncherSettings) -> Vec<PathBuf> {
    if !s.file_folders.is_empty() {
        return s.file_folders.iter().map(PathBuf::from).collect();
    }
    let p = app.path();
    [p.desktop_dir(), p.document_dir(), p.download_dir(), p.picture_dir(), p.video_dir(), p.audio_dir()]
        .into_iter()
        .filter_map(Result::ok)
        .collect()
}

fn folder_path(app: &AppHandle, folder: KnownFolder) -> Result<PathBuf, String> {
    let p = app.path();
    match folder {
        KnownFolder::Downloads => p.download_dir(),
        KnownFolder::Documents => p.document_dir(),
        KnownFolder::Desktop => p.desktop_dir(),
        KnownFolder::Pictures => p.picture_dir(),
        KnownFolder::Videos => p.video_dir(),
        KnownFolder::Music => p.audio_dir(),
    }
    .map_err(|_| "Windows did not tell me where that folder is.".to_string())
}

fn launcher_settings(app: &AppHandle) -> LauncherSettings {
    app.state::<AppState>().settings.hold().launcher.clone()
}

// ---------------------------------------------------------------- window

static MAKING: Mutex<()> = Mutex::new(());
/// Counts the openings, so a late "close" never closes the next one.
static OPENED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The launcher's window, made (hidden) if it is not there yet. Never from the event-handler thread.
fn own_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let _one = MAKING.hold();
    if let Some(w) = app.get_webview_window(LAUNCHER) {
        return Ok(w);
    }
    WebviewWindowBuilder::new(app, LAUNCHER, WebviewUrl::App("launcher.html".into()))
        .title("VEX Launcher")
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .shadow(false)
        .visible(false)
        .focused(false)
        .build()
}

/// Have the window ready before it is first asked for, but only once the island is up: starting two pages at the same
/// time makes both slower. With the launcher switched off there is no page to keep in memory.
pub fn warm(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        crate::began::wait_for(crate::began::DRAWN, Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1200));
        if !launcher_settings(&app).enabled {
            return;
        }
        match own_window(&app) {
            Ok(w) => {
                crate::began::mark("launcher ready");
                if !w.is_visible().unwrap_or(true) {
                    crate::web::rest(&w, true);
                }
            }
            Err(e) => note!("could not create the launcher window: {e}"),
        }
    });
}

/// The page has loaded: true if the window is already waiting for it on the screen (the shortcut came before the page).
#[tauri::command]
pub fn launcher_waiting(window: WebviewWindow) -> bool {
    window.is_visible().unwrap_or(false)
}

/// Centre horizontally in the upper part of the monitor the pointer is on.
fn place(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LAUNCHER) else { return };
    let monitors = app.available_monitors().unwrap_or_default();
    let cursor = app.cursor_position().ok();
    let chosen = cursor
        .and_then(|c| {
            monitors.iter().find(|m| {
                let (p, s) = (m.position(), m.size());
                c.x >= p.x as f64 && c.x < (p.x + s.width as i32) as f64 && c.y >= p.y as f64 && c.y < (p.y + s.height as i32) as f64
            })
        })
        .or_else(|| monitors.first());
    let Some(m) = chosen else { return };
    let scale = m.scale_factor();
    let (w, h) = ((WIDTH * scale).round() as u32, (HEIGHT * scale).round() as u32);
    let x = m.position().x + (m.size().width as i32 - w as i32) / 2;
    let y = m.position().y + (m.size().height as f64 * 0.14) as i32;
    let _ = win.set_size(PhysicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(x, y));
}

pub fn show(app: &AppHandle) {
    let s = launcher_settings(app);
    if !s.enabled {
        return;
    }
    let Some(win) = app.get_webview_window(LAUNCHER) else {
        // Asked for before it was ready: make it now, away from the thread that runs the windows.
        let app = app.clone();
        std::thread::spawn(move || match own_window(&app) {
            Ok(_) => show(&app),
            Err(e) => note!("could not create the launcher window: {e}"),
        });
        return;
    };
    OPENED.fetch_add(1, Ordering::SeqCst);
    crate::web::rest(&win, false);
    place(app);
    let _ = win.show();
    let _ = win.set_focus();
    let _ = app.emit_to(LAUNCHER, "launcher-open", ());
    app.state::<LauncherHandle>().ensure_fresh(app, &s);
}

/// Shortcut behaviour: open when hidden, ask the page to close (with its exit animation) when visible.
pub fn toggle(app: &AppHandle) {
    let visible = app.get_webview_window(LAUNCHER).and_then(|w| w.is_visible().ok()).unwrap_or(false);
    if visible {
        let _ = app.emit_to(LAUNCHER, "launcher-close", ());
        // The page closes itself, with its exit animation. One that has failed cannot, and must not stay on top.
        let app = app.clone();
        let opened = OPENED.load(Ordering::SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            if OPENED.load(Ordering::SeqCst) == opened && app.get_webview_window(LAUNCHER).is_some_and(|w| w.is_visible().unwrap_or(false)) {
                launcher_hide(app);
            }
        });
    } else {
        show(app);
    }
}

#[tauri::command]
pub fn launcher_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window(LAUNCHER) {
        let _ = w.hide();
        crate::web::rest(&w, true);
    }
}

// ---------------------------------------------------------------- search

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub rows: Vec<Row>,
    /// App discovery has not finished for the first time yet.
    pub apps_loading: bool,
    /// The file index is being built or has never been built.
    pub files_loading: bool,
}

/// Open a file or folder with its usual program. Programs and scripts are not run.
pub fn open_document(p: &Path) -> Result<(), String> {
    if !p.exists() {
        return Err("it no longer exists".into());
    }
    if p.is_file() && is_runnable(p) {
        return Err("programs and scripts cannot be opened by a routine; add it as an app instead".into());
    }
    sys::open_path(p)
}

/// `url` has been checked to be a web address.
pub fn open_link(url: &str) -> Result<(), String> {
    sys::open_url(url)
}

fn with_inputs<T>(app: &AppHandle, h: &LauncherHandle, settings: &LauncherSettings, f: impl FnOnce(&Inputs) -> T) -> T {
    let routines = app.try_state::<crate::routines::Routines>().map(|r| r.entries()).unwrap_or_default();
    let widgets = app.try_state::<crate::hub::HubHandle>().map(|h| h.widgets()).unwrap_or_default();
    let clipboard = app.try_state::<crate::clipboard::ClipboardHandle>().filter(|c| settings.clipboard && c.status().enabled);
    let find = |q: &str| -> Vec<ClipEntry> {
        clipboard
            .as_ref()
            .map(|c| {
                c.list(q)
                    .into_iter()
                    .map(|v| ClipEntry { id: v.id, image: v.kind == "image", text: if v.kind == "image" { format!("Image, {} × {}", v.width, v.height) } else { v.preview } })
                    .collect()
            })
            .unwrap_or_default()
    };
    let recent_files = h.inner.recent_files.hold();
    let state = h.inner.state.hold();
    let apps = h.inner.apps.hold();
    let files = h.inner.files.hold();
    let inputs = Inputs {
        settings,
        state: &state,
        apps: &apps,
        apps_ready: h.inner.apps_ready.load(Ordering::SeqCst),
        files: &files.entries,
        routines: &routines,
        recent_files: &recent_files,
        widgets: &widgets,
        clips: if clipboard.is_some() { Some(&find) } else { None },
    };
    f(&inputs)
}

#[tauri::command]
pub async fn launcher_search(app: AppHandle, handle: State<'_, LauncherHandle>, query: String, filter: Option<Filter>) -> Result<SearchResponse, String> {
    let s = launcher_settings(&app);
    if !s.enabled {
        return Ok(SearchResponse { rows: Vec::new(), apps_loading: false, files_loading: false });
    }
    let rows = with_inputs(&app, &handle, &s, |i| search::search(&query, filter.unwrap_or_default(), i));
    let apps_loading = s.apps && !handle.inner.apps_ready.load(Ordering::SeqCst);
    let files_loading = s.files && handle.inner.files.hold().updated.is_none();
    Ok(SearchResponse { rows, apps_loading, files_loading })
}

// ---------------------------------------------------------------- running

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunOutcome {
    /// Shown briefly when the launcher stays open or the action needs a word of explanation.
    pub message: Option<String>,
}

/// File types Windows would *run* when opened. The launcher shows these in Explorer instead.
fn is_runnable(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "exe" | "com" | "bat" | "cmd" | "msi" | "msp" | "scr" | "ps1" | "psm1" | "vbs" | "vbe" | "js" | "jse" | "wsf" | "wsh" | "hta" | "cpl" | "reg" | "lnk" | "url" | "pif" | "jar" | "appx" | "msix"
    )
}

#[tauri::command]
pub async fn launcher_run(
    app: AppHandle,
    handle: State<'_, LauncherHandle>,
    input: String,
    target: Target,
    reveal: Option<bool>,
) -> Result<RunOutcome, String> {
    let s = launcher_settings(&app);
    if !s.enabled {
        return Err("The launcher is switched off.".into());
    }
    let key = with_inputs(&app, &handle, &s, |i| search::validate(&input, &target, i).map(|_| search::use_key(&target, i.widgets)))?;
    let out = run_target(&app, &handle, &s, target, reveal)?;
    if let Some(key) = key.filter(|_| s.remember_recents) {
        handle.inner.state.hold().record_use(&key);
        handle.save_state();
    }
    Ok(out)
}

fn run_target(app: &AppHandle, handle: &LauncherHandle, s: &LauncherSettings, target: Target, reveal: Option<bool>) -> Result<RunOutcome, String> {

    match target {
        Target::App { id } => {
            let entry = {
                let apps = handle.inner.apps.hold();
                apps.iter().find(|a| a.id == id).cloned()
            };
            let Some(entry) = entry else {
                return Err("That app is no longer installed.".into());
            };
            if let Err(e) = sys::launch_app(&entry) {
                if entry.kind == AppKind::Desktop && !Path::new(&entry.id).exists() {
                    // The shortcut is gone: drop it everywhere so it stops being offered.
                    handle.inner.apps.hold().retain(|a| a.id != entry.id);
                    handle.inner.state.hold().forget_app(&entry.id);
                    handle.save_state();
                    return Err(format!("{} is no longer installed. I removed it from the list.", entry.name));
                }
                return Err(e);
            }
            if s.remember_recents {
                let now_ms = unix_now() * 1000;
                handle.inner.state.hold().record_launch(Remembered { id: entry.id, name: entry.name, kind: entry.kind }, now_ms);
                handle.save_state();
            }
            Ok(RunOutcome { message: None })
        }
        Target::File { path } => {
            let p = PathBuf::from(&path);
            if !p.exists() {
                handle.inner.files.hold().entries.retain(|f| f.path != path);
                handle.inner.recent_files.hold().retain(|f| f.path != path);
                return Err("That file or folder no longer exists. I removed it from the list.".into());
            }
            if reveal.unwrap_or(false) {
                sys::reveal(&p)?;
                return Ok(RunOutcome { message: None });
            }
            if p.is_file() && is_runnable(&p) {
                sys::reveal(&p)?;
                return Ok(RunOutcome { message: Some("Programs and scripts are shown in Explorer, not run from here.".into()) });
            }
            sys::open_path(&p)?;
            Ok(RunOutcome { message: None })
        }
        Target::Routine { id } => {
            // The launcher closes at once; opening several apps takes a moment.
            let r = app.state::<crate::routines::Routines>().inner().clone();
            let app = app.clone();
            std::thread::spawn(move || {
                if let Ok(run) = r.run(&app, &id, false) {
                    if let Some(first) = run.problems.first() {
                        app.state::<crate::hub::HubHandle>().say(&app, &run.name, Some(first.clone()), 8_000);
                    }
                }
            });
            Ok(RunOutcome { message: None })
        }
        Target::Clip { id } => {
            app.state::<crate::clipboard::ClipboardHandle>().copy(id)?;
            Ok(RunOutcome { message: Some("Copied".into()) })
        }
        Target::Command { action } => run_action(app, s, action),
    }
}

fn run_action(app: &AppHandle, s: &LauncherSettings, action: Action) -> Result<RunOutcome, String> {
    match action {
        Action::OpenFolder { folder } => {
            let p = folder_path(app, folder)?;
            sys::open_path(&p)?;
            Ok(RunOutcome { message: None })
        }
        Action::OpenVexSettings => {
            let app = app.clone();
            // Building a window must stay off the command thread on Windows.
            std::thread::spawn(move || {
                let _ = crate::open_settings_window(&app);
            });
            Ok(RunOutcome { message: None })
        }
        Action::OpenWindowsSettings => {
            sys::open_windows_settings()?;
            Ok(RunOutcome { message: None })
        }
        Action::WebSearch { query } => {
            let url = vex_core::launcher::commands::web_search_url(s.web_engine, &s.custom_engine, &query).ok_or("That search could not be made. If you use your own search address, check it in Launcher settings.")?;
            sys::open_url(&url)?;
            Ok(RunOutcome { message: None })
        }
        Action::SiteSearch { site, query } => {
            sys::open_url(&vex_core::launcher::commands::site_search_url(&site, &query).ok_or("That search text is empty or too long.")?)?;
            Ok(RunOutcome { message: None })
        }
        Action::Control { what } => control(app, what),
        // Shown or copied by the page itself; nothing to run natively.
        Action::Calc { .. } | Action::Time | Action::Date => Ok(RunOutcome { message: None }),
        Action::Timer { seconds, label } => {
            let name = if label.is_empty() { format_duration(seconds) } else { label };
            app.state::<crate::hub::HubHandle>().start_countdown(app, &name, seconds * 1000)?;
            Ok(RunOutcome { message: Some(format!("Timer started: {}", format_duration(seconds))) })
        }
        Action::Note { text } => {
            app.state::<crate::hub::HubHandle>().add_note(app, &text)?;
            Ok(RunOutcome { message: Some("Saved to Notes".into()) })
        }
        // AI commands go through launcher_ai_send so the answer can stream.
        Action::Ai { .. } => Err("AI commands are started with the AI button.".into()),
        Action::Fill { .. } | Action::Invalid => Err("That entry cannot be run.".into()),
    }
}

fn control(app: &AppHandle, what: Control) -> Result<RunOutcome, String> {
    let done = Ok(RunOutcome { message: None });
    let said = |m: &str| Ok(RunOutcome { message: Some(m.to_string()) });
    let media = |c| app.state::<crate::media::MediaHandle>().send(c);
    let volume = |c| app.state::<crate::volume::VolumeHandle>().run(app, c);
    match what {
        Control::Screenshot { mode } => {
            let mode = match mode {
                Shot::Region => CaptureMode::Region,
                Shot::Screen => CaptureMode::Screen,
                Shot::Window => CaptureMode::Window,
            };
            // The launcher must be gone, and the window behind it in front again, before the picture is taken.
            launcher_hide(app.clone());
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(220));
                let _ = crate::screenshot::capture(&app, mode);
            });
            done
        }
        Control::Lens => {
            launcher_hide(app.clone());
            let app = app.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(220));
                let _ = crate::screenshot::select_for_lens(&app);
            });
            done
        }
        Control::Theme { theme } => {
            let name = match theme {
                Look::Dark => "dark",
                Look::Light => "light",
                Look::System => "system",
            };
            crate::update_settings(app.clone(), app.state::<AppState>(), serde_json::json!({ "appearance": { "theme": name } }))?;
            said(match theme {
                Look::System => "Following the Windows theme",
                Look::Dark => "Dark theme on",
                Look::Light => "Light theme on",
            })
        }
        Control::ShowIsland => {
            crate::reveal_island(app);
            done
        }
        // Building a window must stay off the command thread on Windows.
        Control::OpenHub => window(app, |a| crate::hub::open_window(a, None)),
        Control::OpenWidget { widget } => window(app, move |a| crate::hub::open_window(a, Some(&widget))),
        Control::VexPage { page } => window(app, move |a| crate::open_settings_page(a, Some(&page))),
        Control::OpenConnect => window(app, crate::connect::open_window),
        Control::Volume { percent } => {
            volume(crate::volume::Cmd::Set(i64::from(percent)))?;
            said(&format!("Volume {percent}%"))
        }
        Control::Mute { on } => {
            if volume(crate::volume::Cmd::Get)?.muted != on {
                volume(crate::volume::Cmd::ToggleMute)?;
            }
            said(if on { "Muted" } else { "Sound on" })
        }
        Control::PlayPause => media(TransportCommand::Toggle).and(done),
        Control::Play => media(TransportCommand::Play).and(done),
        Control::Pause => media(TransportCommand::Pause).and(done),
        Control::NextTrack => media(TransportCommand::Next).and(done),
        Control::PreviousTrack => media(TransportCommand::Previous).and(done),
        Control::Lock => sys::lock().and(done),
        Control::WindowsPage { id } => sys::open_settings_page(&id).and(done),
    }
}

fn window(app: &AppHandle, open: impl FnOnce(&AppHandle) -> tauri::Result<()> + Send + 'static) -> Result<RunOutcome, String> {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = open(&app) {
            note!("a window could not be opened: {e}");
        }
    });
    Ok(RunOutcome { message: None })
}

// ---------------------------------------------------------------- preview

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// A picture of what is inside, as a data URL.
    pub image: Option<String>,
    /// The beginning of a text file, or the copied text.
    pub text: Option<String>,
    /// What is in a folder, folders first, and how much there is in all.
    pub items: Vec<Inside>,
    pub count: Option<usize>,
    pub path: Option<String>,
    pub bytes: Option<u64>,
    /// Unix milliseconds.
    pub modified: Option<u64>,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Inside {
    /// Sorts folders first.
    file: bool,
    name: String,
}

const PREVIEW_TEXT: usize = 1500;
/// In the large preview.
const LARGE_TEXT: usize = 12_000;
const INSIDE_SHOWN: usize = 40;
/// A folder with more than this is only counted this far.
const INSIDE_COUNTED: usize = 5_000;

fn inside(folder: &Path) -> (Vec<Inside>, usize) {
    let mut all: Vec<Inside> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| Inside { file: !e.file_type().is_ok_and(|t| t.is_dir()), name: e.file_name().to_string_lossy().into_owned() })
        .filter(|i| !i.name.starts_with('.') && !i.name.eq_ignore_ascii_case("desktop.ini"))
        .take(INSIDE_COUNTED)
        .collect();
    all.sort_by_cached_key(|i| (i.file, i.name.to_lowercase()));
    let count = all.len();
    all.truncate(INSIDE_SHOWN);
    (all, count)
}

/// The beginning of a file if it reads as text.
fn text_start(p: &Path, most: usize) -> Option<String> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(p).ok()?.take(most as u64 * 4).read_to_end(&mut buf).ok()?;
    if buf.is_empty() || buf.contains(&0) {
        return None;
    }
    let text = match std::str::from_utf8(&buf) {
        Ok(t) => t,
        // Cut in the middle of a letter is fine; anything else is not UTF-8.
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&buf[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    Some(text.trim_start_matches('\u{feff}').chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(most).collect())
}

/// What is inside the selected row. Only for rows the launcher itself listed, and never sent anywhere.
#[tauri::command]
pub async fn launcher_preview(app: AppHandle, handle: State<'_, LauncherHandle>, target: Target, large: Option<bool>) -> Result<Preview, String> {
    let (edge, most) = if large.unwrap_or(false) { (1400, LARGE_TEXT) } else { (480, PREVIEW_TEXT) };
    let s = launcher_settings(&app);
    if !s.enabled || !s.preview {
        return Ok(Preview::default());
    }
    with_inputs(&app, &handle, &s, |i| search::validate("", &target, i))?;
    match target {
        Target::File { path } => tauri::async_runtime::spawn_blocking(move || {
            let p = PathBuf::from(&path);
            let Ok(meta) = p.metadata() else { return Err("That file no longer exists.".to_string()) };
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
            let mut out = Preview { path: Some(path), bytes: meta.is_file().then_some(meta.len()), modified, ..Default::default() };
            if meta.is_file() {
                out.image = sys::shell_image(p.as_os_str(), edge, true).or_else(|| sys::shell_image(p.as_os_str(), 480, true)).and_then(|i| vex_core::clipboard::image::encode_png(&vex_core::clipboard::image::thumbnail(&i, edge as u32)).ok()).map(|png| crate::screenshot::data_url(&png));
                if out.image.is_none() {
                    out.text = text_start(&p, most);
                }
            } else {
                let (items, count) = inside(&p);
                (out.items, out.count) = (items, Some(count));
            }
            Ok(out)
        })
        .await
        .map_err(|e| e.to_string())?,
        Target::App { id } => tauri::async_runtime::spawn_blocking(move || {
            let image = sys::shell_image(id.as_ref(), 96, false).and_then(|i| vex_core::clipboard::image::encode_png(&i).ok());
            Ok(Preview { image: image.map(|png| crate::screenshot::data_url(&png)), ..Default::default() })
        })
        .await
        .map_err(|e| e.to_string())?,
        Target::Clip { id } => {
            let c = app.state::<crate::clipboard::ClipboardHandle>();
            let item = c.list("").into_iter().find(|v| v.id == id).ok_or("That is no longer in the clipboard history.")?;
            let image = if large.unwrap_or(false) { c.picture(id).ok().map(|png| crate::screenshot::data_url(&png)) } else { None };
            Ok(Preview { image: image.or(item.thumb), text: c.text_of(id).map(|t| t.chars().take(most).collect()), modified: Some(item.ts_ms), ..Default::default() })
        }
        _ => Ok(Preview::default()),
    }
}

/// Look at a picture file with Lens. Nothing leaves this PC by opening it.
#[tauri::command]
pub async fn launcher_lens(app: AppHandle, handle: State<'_, LauncherHandle>, target: Target) -> Result<(), String> {
    let s = launcher_settings(&app);
    with_inputs(&app, &handle, &s, |i| search::validate("", &target, i))?;
    let Target::File { path } = target else { return Err("That is not a picture.".into()) };
    if !matches!(files::kind_of(&path, false), files::FileKind::Image) {
        return Err("That is not a picture.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        let picture = crate::picture_windows::open(Path::new(&path))?;
        #[cfg(not(windows))]
        let picture = vex_core::clipboard::image::decode_png(&std::fs::read(&path).map_err(|e| e.to_string())?)?;
        crate::lens::show(&app, picture, None)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Start an installed app with administrator rights. Windows asks the user first; VEX itself has no such rights.
#[tauri::command]
pub async fn launcher_run_as_admin(app: AppHandle, handle: State<'_, LauncherHandle>, id: String) -> Result<(), String> {
    let s = launcher_settings(&app);
    with_inputs(&app, &handle, &s, |i| search::validate("", &Target::App { id: id.clone() }, i))?;
    let entry = handle.inner.apps.hold().iter().find(|a| a.id == id).cloned().ok_or("That app is no longer installed.")?;
    // Windows' question waits for the user: not on a thread others need.
    tauri::async_runtime::spawn_blocking(move || sys::run_as_admin(&entry)).await.map_err(|e| e.to_string())?
}

/// Go on in the assistant with a question that was answered here.
#[tauri::command]
pub async fn launcher_ai_keep(app: AppHandle, question: String, answer: String) -> Result<(), String> {
    let (q, a) = (question.trim(), answer.trim());
    if q.is_empty() || a.is_empty() || q.chars().count() + a.chars().count() > 200_000 {
        return Err("There is nothing to continue with.".into());
    }
    let id = app.state::<Arc<crate::ai::AiService>>().chat_from(q, a)?;
    crate::reveal_island(&app);
    let _ = app.emit("assistant-open", id);
    Ok(())
}

// ---------------------------------------------------------------- state, pins, history

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherView {
    pub pins: Vec<Remembered>,
    pub recents: Vec<Recent>,
    pub history: Vec<String>,
    pub apps_count: usize,
    pub apps_updated: Option<u64>,
    pub files_count: usize,
    pub files_updated: Option<u64>,
    pub files_truncated: bool,
    pub files_unreadable: usize,
    pub refreshing: bool,
}

#[tauri::command]
pub async fn launcher_state(handle: State<'_, LauncherHandle>) -> Result<LauncherView, String> {
    let st = handle.inner.state.hold().clone();
    let files = handle.inner.files.hold();
    Ok(LauncherView {
        pins: st.pins,
        recents: st.recents,
        history: st.history,
        apps_count: handle.inner.apps.hold().len(),
        apps_updated: *handle.inner.apps_updated.hold(),
        files_count: files.entries.len(),
        files_updated: files.updated,
        files_truncated: files.truncated,
        files_unreadable: files.unreadable,
        refreshing: handle.inner.apps_refreshing.load(Ordering::SeqCst) || handle.inner.files_refreshing.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub async fn launcher_set_pin(handle: State<'_, LauncherHandle>, id: String, pinned: bool) -> Result<(), String> {
    {
        let mut st = handle.inner.state.hold();
        if pinned {
            let entry = handle.inner.apps.hold().iter().find(|a| a.id == id).cloned();
            let Some(entry) = entry else {
                return Err("That app is not in the launcher's list.".into());
            };
            if !st.pin(Remembered { id: entry.id, name: entry.name, kind: entry.kind }) {
                return Err("You can pin up to 30 apps. Unpin one first.".into());
            }
        } else {
            st.unpin(&id);
        }
    }
    handle.save_state();
    Ok(())
}

/// Remember what was typed (only when the user keeps recents on).
#[tauri::command]
pub async fn launcher_record_search(app: AppHandle, handle: State<'_, LauncherHandle>, text: String) -> Result<(), String> {
    if !launcher_settings(&app).remember_recents {
        return Ok(());
    }
    handle.inner.state.hold().record_search(&text);
    handle.save_state();
    Ok(())
}

/// Clear recent launches and search history. Pins stay.
#[tauri::command]
pub async fn launcher_clear_history(handle: State<'_, LauncherHandle>) -> Result<(), String> {
    handle.inner.state.hold().clear_history();
    handle.save_state();
    Ok(())
}

#[tauri::command]
pub async fn launcher_refresh(app: AppHandle, handle: State<'_, LauncherHandle>) -> Result<(), String> {
    let s = launcher_settings(&app);
    handle.refresh_apps(&app);
    if s.files {
        handle.refresh_files(&app, &s);
    }
    Ok(())
}

/// Small PNG data URL for an app, or None (the page then shows a lettered tile). Looked up lazily and cached.
#[tauri::command]
pub async fn launcher_app_icon(handle: State<'_, LauncherHandle>, id: String) -> Result<Option<String>, String> {
    if let Some(hit) = handle.inner.icons.hold().get(&id) {
        return Ok(hit.clone());
    }
    let entry = handle.inner.apps.hold().iter().find(|a| a.id == id).cloned();
    let icon = entry.and_then(|a| sys::app_icon(&a));
    handle.inner.icons.hold().insert(id, icon.clone());
    Ok(icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_lists_folders_first() {
        let d = tempfile::tempdir().unwrap();
        for f in ["b.txt", "A.txt", "desktop.ini", ".hidden"] {
            std::fs::write(d.path().join(f), "x").unwrap();
        }
        std::fs::create_dir(d.path().join("Zoo")).unwrap();
        let (items, n) = inside(d.path());
        assert_eq!((items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), n), (vec!["Zoo", "A.txt", "b.txt"], 3));
        assert_eq!(inside(Path::new("/no/such")).1, 0);
    }


    #[test]
    fn programs_and_scripts_are_not_run() {
        for n in ["a.exe", "b.BAT", "c.ps1", "d.msi", "e.lnk", "f.js", "g.vbs"] {
            assert!(is_runnable(Path::new(n)), "{n}");
        }
        for n in ["a.pdf", "b.docx", "c.png", "d.txt", "folder", "e.mp4"] {
            assert!(!is_runnable(Path::new(n)), "{n}");
        }
    }

    #[test]
    fn only_text_is_shown_as_text() {
        let d = tempfile::tempdir().unwrap();
        let write = |n: &str, b: &[u8]| {
            let p = d.path().join(n);
            std::fs::write(&p, b).unwrap();
            p
        };
        assert_eq!(text_start(&write("a.txt", "\u{feff}héllo\nyou\u{7}".as_bytes()), PREVIEW_TEXT).as_deref(), Some("héllo\nyou"));
        assert_eq!(text_start(&write("b.bin", b"MZ\0\x01"), PREVIEW_TEXT), None);
        assert_eq!(text_start(&write("c.txt", &[0xff, 0xfe, b'a']), PREVIEW_TEXT), None);
        let long = text_start(&write("d.txt", "é".repeat(9000).as_bytes()), PREVIEW_TEXT).unwrap();
        assert_eq!(long.chars().count(), PREVIEW_TEXT, "a letter cut in half at the end is no problem");
    }
}

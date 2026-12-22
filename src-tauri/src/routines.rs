//! Runs routines. `vex_core::routines` decides what a valid routine is and when it is due; this file reads the PC's state
//! (only what an enabled routine needs), carries out the steps and keeps the file.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use vex_core::jsonfile;
use vex_core::launcher::search::RoutineEntry;
use vex_core::media::TransportCommand;
use vex_core::routines::{day_number, needs, Book, Needs, Now, Routine, Run, Step, Watcher};

/// How often the PC is looked at while an enabled routine is waiting for something.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// Programs opened one after the other, not all at once.
const BETWEEN_OPENS: Duration = Duration::from_millis(400);
const MESSAGE_MS: u64 = 7_000;

struct Inner {
    path: PathBuf,
    book: Mutex<Book>,
    /// Signalled when the routines change, so a new one is watched at once.
    changed: Condvar,
}

#[derive(Clone)]
pub struct Routines {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn local_stamp() -> vex_core::screenshot::Stamp {
    #[cfg(windows)]
    return crate::screenshot_windows::local_stamp();
    #[cfg(not(windows))]
    vex_core::screenshot::Stamp::from_epoch_ms_utc(unix_ms())
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn look(needs: Needs, since: Instant) -> Now {
    let t = local_stamp();
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut now = Now { uptime_ms: since.elapsed().as_millis() as u64, day: day_number(t.year, t.month, t.day), minute: t.hour * 60 + t.minute, ..Now::default() };
    #[cfg(windows)]
    {
        if needs.apps {
            now.running = crate::procs_windows::names().ok();
        }
        if needs.power {
            (now.plugged, now.battery) = crate::sysmon_windows::power();
        }
    }
    #[cfg(not(windows))]
    let _ = needs;
    now
}

impl Routines {
    pub fn start(app: &AppHandle, dir: PathBuf) -> Self {
        let path = dir.join("routines.json");
        let (book, _) = jsonfile::load::<Book>(&path);
        let me = Self { inner: Arc::new(Inner { path, book: Mutex::new(book.unwrap_or_default().repaired()), changed: Condvar::new() }) };
        let (watch, app) = (me.clone(), app.clone());
        if let Err(e) = std::thread::Builder::new().name("vex-routines".into()).spawn(move || watch.watch(&app)) {
            eprintln!("vex: routines cannot start by themselves: {e}");
        }
        me
    }

    fn watch(&self, app: &AppHandle) {
        let since = Instant::now();
        let mut watcher = Watcher::default();
        // Let the island and the other services come up before "when VEX starts" runs.
        std::thread::sleep(Duration::from_secs(3));
        loop {
            let routines = lock(&self.inner.book).routines.clone();
            let need = needs(&routines);
            for id in watcher.due(&routines, look(need, since)) {
                let (me, app) = (self.clone(), app.clone());
                std::thread::spawn(move || {
                    let _ = me.run(&app, &id, true);
                });
            }
            let book = lock(&self.inner.book);
            // Nothing to wait for: sleep until a routine is changed, without looking at anything.
            if book.routines == routines {
                if need.any {
                    drop(self.inner.changed.wait_timeout(book, LOOK_EVERY));
                } else {
                    watcher.forget();
                    drop(self.inner.changed.wait(book));
                }
            }
        }
    }

    pub fn entries(&self) -> Vec<RoutineEntry> {
        lock(&self.inner.book).routines.iter().map(|r| RoutineEntry { id: r.id.clone(), name: r.name.clone(), steps: r.steps.len() }).collect()
    }

    pub fn export(&self) -> Vec<Routine> {
        lock(&self.inner.book).routines.clone()
    }

    /// Put a backup's routines in place of the ones here. The list of past runs stays.
    pub fn import(&self, app: &AppHandle, routines: Vec<Routine>) -> Result<(), String> {
        self.edit(app, |b| {
            *b = Book { routines, log: std::mem::take(&mut b.log) }.repaired();
            Ok(())
        })
    }

    fn edit<T>(&self, app: &AppHandle, f: impl FnOnce(&mut Book) -> Result<T, String>) -> Result<T, String> {
        let (out, view) = {
            let mut book = lock(&self.inner.book);
            let mut next = book.clone();
            let out = f(&mut next)?;
            jsonfile::save(&self.inner.path, &next).map_err(|e| format!("Your routines could not be saved: {e}"))?;
            *book = next;
            self.inner.changed.notify_all();
            (out, book.clone())
        };
        let _ = app.emit("routines-changed", &view);
        Ok(out)
    }

    /// Carry out a routine's steps in order. A step that fails does not stop the ones after it.
    pub fn run(&self, app: &AppHandle, id: &str, automatic: bool) -> Result<Run, String> {
        let r = lock(&self.inner.book).get(id).cloned().ok_or("That routine no longer exists.")?;
        let mut run = Run { name: r.name.clone(), at_ms: unix_ms(), automatic, done: 0, problems: Vec::new() };
        let mut opened = false;
        let mut said = false;
        for step in &r.steps {
            if matches!(step, Step::OpenApp { .. } | Step::OpenPath { .. } | Step::OpenLink { .. }) {
                if opened {
                    std::thread::sleep(BETWEEN_OPENS);
                }
                opened = true;
            }
            said |= matches!(step, Step::Message { .. });
            match self.step(app, step) {
                Ok(()) => run.done += 1,
                Err(e) => run.problems.push(e),
            }
        }
        // A routine that started by itself says so, unless it has something of its own to say.
        if automatic && (!said || !run.problems.is_empty()) {
            let detail = if run.problems.is_empty() { None } else { Some(format!("{} of {} steps failed", run.problems.len(), r.steps.len())) };
            app.state::<crate::hub::HubHandle>().say(app, &r.name, detail, MESSAGE_MS);
        }
        let done = run.clone();
        self.edit(app, |b| {
            b.record(done);
            Ok(())
        })?;
        Ok(run)
    }

    fn step(&self, app: &AppHandle, step: &Step) -> Result<(), String> {
        match step {
            Step::OpenApp { id, name } => app.state::<crate::launcher::LauncherHandle>().open_app(app, id).map_err(|e| format!("{name}: {e}")),
            Step::OpenPath { path } => crate::launcher::open_document(std::path::Path::new(path)).map_err(|e| format!("{path}: {e}")),
            Step::OpenLink { url } => crate::launcher::open_link(url).map_err(|e| format!("{url}: {e}")),
            Step::Timer { minutes, label } => {
                let label = if label.is_empty() { format!("{minutes} min") } else { label.clone() };
                app.state::<crate::hub::HubHandle>().start_countdown(app, &label, u64::from(*minutes) * 60_000).map(|_| ()).map_err(|e| format!("Timer: {e}"))
            }
            Step::Volume { percent } => app.state::<crate::volume::VolumeHandle>().run(app, crate::volume::Cmd::Set(i64::from(*percent))).map(|_| ()).map_err(|e| format!("Volume: {e}")),
            // Nothing playing is what the user wanted from "pause", so that is not a problem.
            Step::PauseMedia => {
                let _ = app.state::<crate::media::MediaHandle>().send(TransportCommand::Pause);
                Ok(())
            }
            Step::PlayMedia => app.state::<crate::media::MediaHandle>().send(TransportCommand::Play).map_err(|e| format!("Play: {e}")),
            Step::Message { text } => {
                app.state::<crate::hub::HubHandle>().say(app, text, None, MESSAGE_MS);
                Ok(())
            }
        }
    }
}

#[tauri::command]
pub fn routines_get(r: State<Routines>) -> Book {
    lock(&r.inner.book).clone()
}

/// Add (empty id) or replace a routine. Returns its id.
#[tauri::command]
pub async fn routine_save(app: AppHandle, r: State<'_, Routines>, routine: Routine) -> Result<String, String> {
    r.edit(&app, |b| b.save(routine))
}

#[tauri::command]
pub async fn routine_delete(app: AppHandle, r: State<'_, Routines>, id: String) -> Result<(), String> {
    r.edit(&app, |b| {
        b.delete(&id);
        Ok(())
    })
}

#[tauri::command]
pub async fn routine_run(app: AppHandle, r: State<'_, Routines>, id: String) -> Result<Run, String> {
    let r = r.inner().clone();
    tauri::async_runtime::spawn_blocking(move || r.run(&app, &id, false)).await.map_err(|e| e.to_string())?
}

/// Let the user choose a file or folder to open. None when they cancel.
#[tauri::command]
pub async fn routine_pick_path(app: AppHandle, folder: bool) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let d = app.dialog().file().set_title(if folder { "Choose a folder to open" } else { "Choose a file to open" });
        let p = if folder { d.blocking_pick_folder() } else { d.blocking_pick_file() };
        p.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choices {
    /// Installed apps, by name.
    apps: Vec<vex_core::launcher::AppEntry>,
    /// File names of programs that are running now, for "when an app opens".
    running: Vec<String>,
    /// The list of installed apps is still being made.
    loading: bool,
}

#[tauri::command]
pub async fn routine_choices(app: AppHandle, launcher: State<'_, crate::launcher::LauncherHandle>) -> Result<Choices, String> {
    let (mut apps, loading) = launcher.apps(&app);
    apps.sort_by_key(|a| a.name.to_lowercase());
    #[cfg(windows)]
    let mut running: Vec<String> = crate::procs_windows::own_names().unwrap_or_default().into_iter().collect();
    #[cfg(not(windows))]
    let mut running: Vec<String> = Vec::new();
    running.sort();
    Ok(Choices { apps, running, loading })
}

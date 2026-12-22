//! Looking after the user's own data: saving settings without holding up the interface, saying when something went
//! wrong with a file, and backups. What a backup may contain and how a file is checked is in `vex_core::backup`.

use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use vex_core::{
    backup::{self, Backup, Contents, Part},
    jsonfile,
    Settings, SettingsStore,
};

/// What was here before the last restore. Overwritten by the next one.
const BEFORE_RESTORE: &str = "before-restore.json";
/// Island, launcher, Lens and screenshot.
const SHORTCUTS: usize = 4;
/// While a slider is dragged there are many changes a second; the disk sees one of them in this time.
pub const REST: Duration = Duration::from_millis(250);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------- saving settings

#[derive(Default)]
struct Queue {
    next: Option<Settings>,
    writing: bool,
}

/// Writes settings on its own thread. Saving waits for the disk, and `update_settings` runs on the interface thread.
#[derive(Clone)]
pub struct Saver {
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

impl Saver {
    /// `result` hears about every write: nothing, or why it failed.
    pub fn start(store: SettingsStore, rest: Duration, result: impl Fn(Option<String>) + Send + 'static) -> Self {
        let me = Self { queue: Arc::default() };
        let queue = me.queue.clone();
        let spawned = std::thread::Builder::new().name("vex-settings".into()).spawn(move || {
            let (state, changed) = &*queue;
            loop {
                let mut q = lock(state);
                let next = loop {
                    match q.next.take() {
                        Some(s) => break s,
                        None => q = changed.wait(q).unwrap_or_else(|e| e.into_inner()),
                    }
                };
                q.writing = true;
                drop(q);
                result(store.save(&next).err().map(|e| e.to_string()));
                lock(state).writing = false;
                changed.notify_all();
                std::thread::sleep(rest);
            }
        });
        if let Err(e) = spawned {
            eprintln!("vex: settings cannot be saved: {e}");
        }
        me
    }

    pub fn save(&self, s: Settings) {
        lock(&self.queue.0).next = Some(s);
        self.queue.1.notify_all();
    }

    /// Before VEX closes: wait until everything is written (but not for ever, should the disk hang).
    pub fn finish(&self) {
        let q = lock(&self.queue.0);
        drop(self.queue.1.wait_timeout_while(q, Duration::from_secs(3), |q| q.next.is_some() || q.writing));
    }
}

// ---------------------------------------------------------------- notices

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub id: String,
    pub text: String,
}

/// Problems the user should hear about, shown in Settings until they are dismissed or solved.
#[derive(Default)]
pub struct Notices {
    all: Mutex<Vec<Notice>>,
}

impl Notices {
    /// One text per id; `None` takes it away. True when something changed.
    fn set(&self, id: &str, text: Option<String>) -> bool {
        let mut all = lock(&self.all);
        let before = all.clone();
        match text {
            Some(text) => match all.iter_mut().find(|n| n.id == id) {
                Some(n) => n.text = text,
                None => all.push(Notice { id: id.into(), text }),
            },
            None => all.retain(|n| n.id != id),
        }
        *all != before
    }
}

pub fn notice(app: &AppHandle, id: &str, text: Option<String>) {
    let n = app.state::<Notices>();
    if n.set(id, text) {
        let all = lock(&n.all).clone();
        let _ = app.emit("notices-changed", all);
    }
}

/// What a damaged file means to the user.
fn damaged(n: &jsonfile::Notice) -> String {
    let (what, fresh) = match n.file.as_str() {
        "settings.json" => ("Your settings", "VEX is using its standard settings."),
        "chats.json" => ("Your saved chats", "The list starts empty."),
        "hub.json" => ("The layout of your widgets", "The Hub starts with its first layout."),
        "routines.json" => ("Your routines", "The list starts empty."),
        "launcher.json" => ("Your pinned apps and recent searches", "They start empty."),
        "connect-devices.json" => ("The list of paired phones", "Pair your phone again."),
        "timers.json" => ("Your timers", "They start empty."),
        "notes.json" => ("Your notes", "The list starts empty."),
        _ => ("Some saved data", "VEX starts that part afresh."),
    };
    let now = if n.restored { "VEX went back to the version from before the last change." } else { fresh };
    format!("{what} could not be read because the file was damaged. {now} The damaged file is kept in the data folder as {}.corrupt.", n.file)
}

/// The shortcuts were just registered: these are the ones that could not be.
pub fn shortcut_problems(app: &AppHandle, problems: Vec<String>) {
    let mut problems = problems.into_iter();
    for i in 0..SHORTCUTS {
        notice(app, &format!("shortcut-{i}"), problems.next());
    }
}

/// Collect what happened while the files were read at start-up, and point to it on the island.
pub fn report_start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // The island needs a moment to be there.
        std::thread::sleep(Duration::from_secs(4));
        let files = jsonfile::notices();
        for n in &files {
            notice(&app, &format!("damaged-{}", n.file), Some(damaged(n)));
        }
        if !files.is_empty() {
            app.state::<crate::hub::HubHandle>().say(&app, "A file was damaged", Some("Details are in Settings".into()), 8_000);
        }
    });
}

#[tauri::command]
pub fn notices_get(n: State<Notices>) -> Vec<Notice> {
    lock(&n.all).clone()
}

#[tauri::command]
pub fn notice_dismiss(app: AppHandle, id: String) {
    notice(&app, &id, None);
}

// ---------------------------------------------------------------- backups

/// The backup that was opened and checked, waiting for the user to choose what to restore.
#[derive(Default)]
pub struct Opened(Mutex<Option<Backup>>);

fn collect(app: &AppHandle, parts: &[Part]) -> Result<Backup, String> {
    let mut b = Backup::new(unix_ms());
    for part in parts {
        match part {
            Part::Settings => b.settings = Some(serde_json::to_value(&*lock(&app.state::<crate::AppState>().settings)).map_err(|e| e.to_string())?),
            Part::Widgets => b.widgets = Some(app.state::<crate::hub::HubHandle>().export()?),
            Part::Routines => b.routines = Some(app.state::<crate::routines::Routines>().export()),
            Part::Launcher => b.launcher = Some(app.state::<crate::launcher::LauncherHandle>().export_pins()),
            Part::Chats => b.chats = Some(app.state::<Arc<crate::ai::AiService>>().chats_export()?),
        }
    }
    Ok(b)
}

/// Put the chosen parts in place. One that fails does not stop the others; what failed is returned in words.
fn apply(app: &AppHandle, b: &Backup, parts: &[Part], waiting: bool) -> Vec<String> {
    let mut problems = Vec::new();
    for part in parts {
        let done = match part {
            Part::Settings => {
                if let Some(s) = b.settings() {
                    crate::apply_settings(app, s);
                }
                Ok(())
            }
            Part::Widgets => b.widgets.clone().map_or(Ok(()), |w| app.state::<crate::hub::HubHandle>().import(app, w)),
            Part::Routines => if waiting { b.routines_waiting() } else { b.routines.clone() }.map_or(Ok(()), |r| app.state::<crate::routines::Routines>().import(app, r)),
            Part::Launcher => b.launcher.clone().map_or(Ok(()), |p| app.state::<crate::launcher::LauncherHandle>().import_pins(app, p)),
            Part::Chats => b.chats.clone().map_or(Ok(()), |c| app.state::<Arc<crate::ai::AiService>>().chats_import(c)),
        };
        if let Err(e) = done {
            problems.push(e);
        }
    }
    problems
}

fn read_backup(app: &AppHandle, path: &Path) -> Result<Backup, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("The file could not be opened: {e}"))?.len();
    if size > backup::MAX_BYTES {
        return Err("This file is too large to be a VEX backup.".into());
    }
    let text = std::fs::read_to_string(path).map_err(|_| "This is not a VEX backup, or it is damaged.".to_string())?;
    Backup::parse(&text, app.state::<crate::hub::HubHandle>().catalog())
}

fn before_restore(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join(BEFORE_RESTORE))
}

async fn off_thread<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// Ask where, then write the chosen parts. `None` when the user closed the dialog.
#[tauri::command]
pub async fn backup_save(app: AppHandle, parts: Vec<Part>) -> Result<Option<String>, String> {
    if parts.is_empty() {
        return Err("Choose what to put in the backup.".into());
    }
    off_thread(move || {
        let t = crate::routines::local_stamp();
        let name = format!("VEX backup {:04}-{:02}-{:02}.json", t.year, t.month, t.day);
        let Some(to) = app.dialog().file().set_title("Save a VEX backup").set_file_name(name).add_filter("VEX backup", &["json"]).blocking_save_file() else { return Ok(None) };
        let to = to.into_path().map_err(|e| e.to_string())?;
        let bytes = collect(&app, &parts)?.to_json()?;
        std::fs::write(&to, bytes).map_err(|e| format!("The backup could not be saved: {e}"))?;
        Ok(Some(to.to_string_lossy().into_owned()))
    })
    .await
}

/// Let the user choose a file, check it, and say what is in it. Nothing changes yet.
#[tauri::command]
pub async fn backup_open(app: AppHandle) -> Result<Option<Contents>, String> {
    off_thread(move || {
        let Some(from) = app.dialog().file().set_title("Open a VEX backup").add_filter("VEX backup", &["json"]).blocking_pick_file() else { return Ok(None) };
        let b = read_backup(&app, &from.into_path().map_err(|e| e.to_string())?)?;
        let contents = b.contents(&lock(&app.state::<crate::AppState>().settings).clone());
        *lock(&app.state::<Opened>().0) = Some(b);
        Ok(Some(contents))
    })
    .await
}

/// Restore parts of the opened backup. Everything that is here now is kept first, so this can be undone.
#[tauri::command]
pub async fn backup_restore(app: AppHandle, parts: Vec<Part>) -> Result<Vec<String>, String> {
    off_thread(move || {
        let b = lock(&app.state::<Opened>().0).take().ok_or("Open the backup again.")?;
        let keep = collect(&app, &parts)?;
        jsonfile::save_without_copy(&before_restore(&app)?, &keep).map_err(|e| format!("Nothing was restored, because what is here now could not be kept first: {e}"))?;
        Ok(apply(&app, &b, &parts, true))
    })
    .await
}

/// When the last restore was, if it can be undone.
#[tauri::command]
pub async fn backup_undo_info(app: AppHandle) -> Result<Option<u64>, String> {
    off_thread(move || {
        let path = before_restore(&app)?;
        Ok(path.is_file().then(|| read_backup(&app, &path).ok()).flatten().map(|b| b.created_ms))
    })
    .await
}

/// Go back to how it was before the last restore.
#[tauri::command]
pub async fn backup_undo(app: AppHandle) -> Result<Vec<String>, String> {
    off_thread(move || {
        let path = before_restore(&app)?;
        let b = read_backup(&app, &path)?;
        let problems = apply(&app, &b, &b.parts(), false);
        let _ = std::fs::remove_file(path);
        Ok(problems)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn at(offset: i32) -> Settings {
        Settings::default().with_patch(&serde_json::json!({ "island": { "offsetX": offset } })).unwrap()
    }

    #[test]
    fn many_changes_reach_the_disk_as_few_writes_and_the_last_one_wins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (tx, rx) = mpsc::channel();
        let saver = Saver::start(SettingsStore::new(path.clone()), Duration::from_millis(30), move |r| tx.send(r).unwrap());
        for i in 1..=200 {
            saver.save(at(i));
        }
        saver.finish();
        assert_eq!(SettingsStore::new(path).load().settings, at(200));
        let writes = rx.try_iter().inspect(|r| assert_eq!(*r, None)).count();
        assert!((1..=20).contains(&writes), "{writes} writes");
    }

    #[test]
    fn a_save_that_fails_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        std::fs::write(&blocker, "x").unwrap();
        let (tx, rx) = mpsc::channel();
        // a folder cannot be made inside a file
        let saver = Saver::start(SettingsStore::new(blocker.join("settings.json")), Duration::ZERO, move |r| tx.send(r).unwrap());
        saver.save(at(1));
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_some());
    }

    #[test]
    fn notices_are_kept_once_and_go_when_solved() {
        let n = Notices::default();
        assert!(n.set("save", Some("a".into())));
        assert!(!n.set("save", Some("a".into())), "the same problem again is not news");
        assert!(n.set("save", Some("b".into())));
        assert_eq!(lock(&n.all).len(), 1);
        assert!(n.set("save", None) && !n.set("save", None));
    }

    #[test]
    fn a_damaged_file_is_explained() {
        let t = damaged(&jsonfile::Notice { file: "settings.json".into(), restored: true });
        assert!(t.starts_with("Your settings") && t.contains("before the last change") && t.contains("settings.json.corrupt"));
        assert!(damaged(&jsonfile::Notice { file: "chats.json".into(), restored: false }).contains("starts empty"));
    }
}

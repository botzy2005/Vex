//! Running apps: one reading per call, only while the widget is visible. The page names a program; the processes behind
//! that name are looked up again here, so a page can never end a process by number.

use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;
use vex_core::procs::{busiest, group, may_end, remember, App, Before};

#[cfg(windows)]
use crate::procs_windows as platform;
#[cfg(not(windows))]
mod platform {
    use super::HashMap;
    use vex_core::procs::RawProc;
    const MSG: &str = "Running apps are available on Windows only.";
    pub fn read() -> Result<Vec<RawProc>, String> {
        Err(MSG.into())
    }
    pub fn end(_p: &RawProc) -> Result<(), String> {
        Err(MSG.into())
    }
    pub fn describe(_pid: u32) -> Option<String> {
        None
    }
    pub fn pids(_procs: &[RawProc]) -> HashMap<String, u32> {
        HashMap::new()
    }
}

/// How many of the biggest and of the busiest apps the page is given.
const SHOWN: usize = 25;

#[derive(Default)]
pub struct Procs {
    before: Mutex<Option<(Instant, Before)>>,
    /// File name to the program's own name. It does not change while VEX runs.
    names: Mutex<HashMap<String, Option<String>>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ended {
    pub ended: usize,
    pub failed: usize,
}

fn own_exe() -> String {
    std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default()
}

impl Procs {
    pub fn list(&self) -> Result<Vec<App>, String> {
        let procs = platform::read()?;
        let now = Instant::now();
        let last = self.before.lock().unwrap().replace((now, remember(&procs)));
        let elapsed = last.as_ref().map_or(0, |(t, _)| now.duration_since(*t).as_millis() as u64);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut apps = busiest(group(&procs, last.as_ref().map(|(_, b)| b), elapsed, cores, &own_exe()), SHOWN);
        let pids = platform::pids(&procs);
        let mut names = self.names.lock().unwrap();
        for a in &mut apps {
            let key = a.exe.to_lowercase();
            if let Some(pid) = pids.get(&key) {
                if let Some(n) = names.entry(key).or_insert_with(|| platform::describe(*pid)) {
                    a.name = n.clone();
                }
            }
        }
        Ok(apps)
    }

    /// Forget the last reading, so the first numbers after a pause are not an average over it.
    pub fn reset(&self) {
        *self.before.lock().unwrap() = None;
    }

    pub fn end(&self, exe: &str) -> Result<Ended, String> {
        if !may_end(exe, &own_exe()) {
            return Err("VEX does not end this one: Windows needs it to keep running.".into());
        }
        let mut out = Ended { ended: 0, failed: 0 };
        let mut why = None;
        for p in platform::read()?.iter().filter(|p| p.own && p.exe.eq_ignore_ascii_case(exe)) {
            match platform::end(p) {
                Ok(()) => out.ended += 1,
                Err(e) => {
                    out.failed += 1;
                    why = Some(e);
                }
            }
        }
        match (out.ended, why) {
            (0, Some(e)) => Err(format!("Windows did not allow it: {e}")),
            (0, None) => Err("It is no longer running.".into()),
            _ => Ok(out),
        }
    }
}

#[tauri::command]
pub async fn procs_list(procs: tauri::State<'_, Procs>) -> Result<Vec<App>, String> {
    procs.list()
}

#[tauri::command]
pub fn procs_reset(procs: tauri::State<'_, Procs>) {
    procs.reset();
}

/// End every process of one program, after the page asked the user to confirm.
#[tauri::command]
pub async fn procs_end(procs: tauri::State<'_, Procs>, exe: String) -> Result<Ended, String> {
    procs.end(&exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_needs_is_refused_before_anything_is_looked_up() {
        for exe in ["csrss.exe", "explorer.exe", "", &own_exe()] {
            assert!(Procs::default().end(exe).err().unwrap().contains("Windows needs it"), "{exe}");
        }
    }
}

//! How long VEX takes to be there after it was started. Shown on the Developer page; never saved or sent.

use vex_core::lock::Lock;
use serde::Serialize;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mark {
    name: &'static str,
    ms: u64,
}

/// The island's page has drawn itself for the first time.
pub const DRAWN: &str = "island drawn";

static BEGAN: OnceLock<Instant> = OnceLock::new();
static MARKS: Mutex<Vec<Mark>> = Mutex::new(Vec::new());
static REACHED: Condvar = Condvar::new();

pub fn began() {
    let _ = BEGAN.set(Instant::now());
}

/// How long VEX has been running.
#[cfg(windows)]
pub fn up_for() -> Duration {
    BEGAN.get().map(|t| t.elapsed()).unwrap_or_default()
}

/// Note that `name` has been reached. Only the first time counts.
pub fn mark(name: &'static str) {
    let Some(t) = BEGAN.get() else { return };
    let mut all = MARKS.hold();
    if all.iter().any(|m| m.name == name) {
        return;
    }
    let ms = t.elapsed().as_millis() as u64;
    note!("{name} after {ms} ms");
    all.push(Mark { name, ms });
    REACHED.notify_all();
}

/// Wait until `name` has been reached, or `most` has passed.
pub fn wait_for(name: &str, most: Duration) -> bool {
    let all = MARKS.hold();
    let (all, _) = REACHED.wait_timeout_while(all, most, |a| !a.iter().any(|m| m.name == name)).unwrap_or_else(|e| e.into_inner());
    all.iter().any(|m| m.name == name)
}

#[tauri::command]
pub fn start_times() -> Vec<Mark> {
    MARKS.hold().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_time_counts() {
        began();
        assert!(!wait_for("test-c", Duration::from_millis(20)));
        let later = std::thread::spawn(|| wait_for("test-c", Duration::from_secs(10)));
        mark("test-a");
        mark("test-b");
        mark("test-a");
        let mine: Vec<_> = start_times().into_iter().filter(|m| m.name.starts_with("test-")).collect();
        assert_eq!(mine.iter().map(|m| m.name).collect::<Vec<_>>(), ["test-a", "test-b"]);
        mark("test-c");
        assert!(later.join().unwrap());
        assert!(mine[0].ms <= mine[1].ms);
    }
}

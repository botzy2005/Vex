//! How long VEX takes to be there after it was started. Shown on the Developer page; never saved or sent.

use serde::Serialize;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mark {
    name: &'static str,
    ms: u64,
}

static BEGAN: OnceLock<Instant> = OnceLock::new();
static MARKS: Mutex<Vec<Mark>> = Mutex::new(Vec::new());

pub fn began() {
    let _ = BEGAN.set(Instant::now());
}

/// Note that `name` has been reached. Only the first time counts.
pub fn mark(name: &'static str) {
    let Some(t) = BEGAN.get() else { return };
    let mut all = MARKS.lock().unwrap_or_else(|e| e.into_inner());
    if all.iter().any(|m| m.name == name) {
        return;
    }
    let ms = t.elapsed().as_millis() as u64;
    if cfg!(debug_assertions) {
        eprintln!("vex: {name} after {ms} ms");
    }
    all.push(Mark { name, ms });
}

#[tauri::command]
pub fn start_times() -> Vec<Mark> {
    MARKS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_time_counts() {
        began();
        mark("test-a");
        mark("test-b");
        mark("test-a");
        let mine: Vec<_> = start_times().into_iter().filter(|m| m.name.starts_with("test-")).collect();
        assert_eq!(mine.iter().map(|m| m.name).collect::<Vec<_>>(), ["test-a", "test-b"]);
        assert!(mine[0].ms <= mine[1].ms);
    }
}

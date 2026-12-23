//! Where VEX writes down what went wrong. The installed app has no console, so without this an error left no trace.
//! Rules in `vex_core::logfile`: stays on this PC, never what the user typed, copied, captured or asked.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use tauri::WebviewWindow;
use vex_core::logfile::LogFile;

static LOG: OnceLock<LogFile> = OnceLock::new();
/// A page that fails over and over must not push everything else out of the log.
const MOST_FROM_PAGES: u32 = 40;
static FROM_PAGES: AtomicU32 = AtomicU32::new(0);

/// Write a line to VEX's log, as with `format!`.
macro_rules! note {
    ($($a:tt)*) => { $crate::log::write(&format!($($a)*)) };
}

pub fn start(dir: &Path, version: &str) {
    let _ = LOG.set(LogFile::new(dir));
    write(&format!("VEX {version} started"));
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        write(&format!("a part of VEX failed ({}): {info}", thread.name().unwrap_or("unnamed")));
        usual(info);
    }));
}

pub fn write(text: &str) {
    if cfg!(debug_assertions) {
        eprintln!("vex: {text}");
    }
    if let Some(log) = LOG.get() {
        let s = crate::routines::local_stamp();
        log.line(&format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", s.year, s.month, s.day, s.hour, s.minute, s.second), text);
    }
}

/// An error inside one of VEX's own pages.
#[tauri::command]
pub fn page_problem(window: WebviewWindow, text: String) {
    if FROM_PAGES.fetch_add(1, Ordering::Relaxed) < MOST_FROM_PAGES {
        write(&format!("the {} page: {text}", window.label()));
    }
}

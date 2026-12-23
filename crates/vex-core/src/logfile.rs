//! VEX's own log: a small text file in its data folder that says what went wrong, for the user to look at. It stays on
//! the PC. What is written is about VEX, never what the user typed, copied, captured or asked.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::lock::Lock;

pub const NAME: &str = "vex.log";
const OLD: &str = "vex.old.log";
/// Two of these at most.
const MOST: u64 = 256 * 1024;
const LINE: usize = 1500;

pub struct LogFile {
    dir: PathBuf,
    open: Mutex<Option<(File, u64)>>,
}

impl LogFile {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf(), open: Mutex::new(None) }
    }

    /// One line. If it cannot be written there is nobody to tell, so it is dropped.
    pub fn line(&self, stamp: &str, text: &str) {
        let mut clean: String = text.chars().map(|c| if c == '\r' || (c.is_control() && c != '\n') { ' ' } else { c }).take(LINE).collect();
        clean = clean.trim().replace('\n', "\n    ");
        let line = format!("{stamp}  {clean}\n");
        let mut open = self.open.hold();
        if open.as_ref().is_some_and(|(_, n)| n + line.len() as u64 > MOST) {
            *open = None; // closed first: Windows does not rename an open file
            let _ = std::fs::rename(self.dir.join(NAME), self.dir.join(OLD));
        }
        if open.is_none() {
            let _ = std::fs::create_dir_all(&self.dir);
            let path = self.dir.join(NAME);
            if std::fs::metadata(&path).is_ok_and(|m| m.len() + line.len() as u64 > MOST) {
                let _ = std::fs::rename(&path, self.dir.join(OLD));
            }
            *open = OpenOptions::new().create(true).append(true).open(&path).ok().map(|f| {
                let n = f.metadata().map(|m| m.len()).unwrap_or(0);
                (f, n)
            });
        }
        if let Some((f, n)) = open.as_mut() {
            if f.write_all(line.as_bytes()).is_ok() {
                *n += line.len() as u64;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_kept_and_the_file_stays_small() {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::new(&dir.path().join("new"));
        log.line("2026-01-02 03:04:05", "first\r\nsecond\u{7}");
        let read = |n: &str| std::fs::read_to_string(dir.path().join("new").join(n)).unwrap_or_default();
        assert_eq!(read(NAME), "2026-01-02 03:04:05  first \n    second\n");
        log.line("t", &"x".repeat(10_000));
        assert!(read(NAME).len() < 1700, "one line cannot fill it");
        for _ in 0..600 {
            log.line("t", &"y".repeat(1400));
        }
        assert!(read(NAME).len() as u64 <= MOST && read(OLD).len() as u64 <= MOST && !read(OLD).is_empty());
        // another start goes on in the same file
        let before = read(NAME).len();
        LogFile::new(&dir.path().join("new")).line("t", "again");
        assert_eq!(read(NAME).len(), before + "t  again\n".len());
    }
}

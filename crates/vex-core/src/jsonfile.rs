//! Local JSON documents that survive crashes, power cuts and damage.
//!
//! * A save writes a new file, waits until it is on the disk, and renames it into place: a crash leaves the old file or
//!   the new one, never half of one.
//! * The file before it stays beside it as `<name>.bak`, and is used when the file itself cannot be parsed.
//! * A file that cannot be parsed is renamed to `<name>.corrupt`, so nothing is thrown away.
//! * A file that is there but cannot be opened (a virus scanner or a backup tool has it for a moment) is tried again.
//!   It is never mistaken for a missing one, which would start afresh and then overwrite it.
//!
//! What went wrong is collected, so the app can say it instead of quietly showing defaults.

use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

/// Something that was damaged when it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// File name without its folder.
    pub file: String,
    /// The copy from before the last change was used.
    pub restored: bool,
}

static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());

/// Everything that was damaged so far.
pub fn notices() -> Vec<Notice> {
    NOTICES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn note(path: &Path, restored: bool) {
    let n = Notice { file: path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(), restored };
    let mut all = NOTICES.lock().unwrap_or_else(|e| e.into_inner());
    if !all.contains(&n) {
        all.push(n);
    }
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(ending);
    s.into()
}

/// Read a file that may be in use for a moment. `Ok(None)` means there is no file.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    let mut left = 6;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                left -= 1;
                if left == 0 {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn write(path: &Path, bytes: &[u8], keep_previous: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = beside(path, ".tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    if keep_previous {
        // The file itself stays where it is meanwhile, so failing here costs nothing but the copy.
        let _ = fs::copy(path, beside(path, ".bak"));
    }
    fs::rename(&tmp, path)
}

/// Save, keeping the version before this one as `<name>.bak`.
pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write(path, &serde_json::to_vec_pretty(value).map_err(io::Error::other)?, true)
}

/// Save without a copy of what was there: for things that must be gone when the user deletes them.
pub fn save_without_copy<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write(path, &serde_json::to_vec(value).map_err(io::Error::other)?, false)
}

/// `(value, damaged)`. A missing file is `(None, false)`. A damaged one is set aside and replaced by the copy from before
/// the last change, if that can be read: `(Some, true)`, else `(None, true)`.
pub fn load<T: DeserializeOwned>(path: &Path) -> (Option<T>, bool) {
    load_with(path, |t| serde_json::from_str(t).ok())
}

pub(crate) fn load_with<T>(path: &Path, parse: impl Fn(&str) -> Option<T>) -> (Option<T>, bool) {
    match read(path) {
        Ok(None) => return (None, false),
        Ok(Some(text)) => {
            if let Some(v) = parse(&text) {
                return (Some(v), false);
            }
            let _ = fs::rename(path, beside(path, ".corrupt"));
        }
        // Still in use: set a copy aside if possible, because the next save replaces it.
        Err(_) => {
            let _ = fs::copy(path, beside(path, ".corrupt"));
        }
    }
    let copy = read(&beside(path, ".bak")).ok().flatten().and_then(|t| parse(&t));
    note(path, copy.is_some());
    (copy, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_missing_and_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("a.json");
        assert_eq!(load::<Vec<u32>>(&p), (None, false));
        save(&p, &vec![1u32, 2]).unwrap();
        assert_eq!(load::<Vec<u32>>(&p), (Some(vec![1, 2]), false));
        assert!(!p.with_extension("json.tmp").exists());
        fs::write(&p, "{nope").unwrap();
        assert_eq!(load::<Vec<u32>>(&p), (None, true), "nothing was there before the first save");
        assert!(p.with_extension("json.corrupt").exists());
        assert!(!p.exists());
    }

    #[test]
    fn a_damaged_file_comes_back_as_it_was_before_the_last_change() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("notes-damaged.json");
        save(&p, &vec![1u32]).unwrap();
        save(&p, &vec![1u32, 2]).unwrap();
        // what a power cut can leave behind: the right length, all zeros
        fs::write(&p, vec![0u8; 40]).unwrap();
        assert_eq!(load::<Vec<u32>>(&p), (Some(vec![1]), true));
        assert!(notices().contains(&Notice { file: "notes-damaged.json".into(), restored: true }));
        // and the next save does not bring the damage back
        save(&p, &vec![1u32, 3]).unwrap();
        assert_eq!(load::<Vec<u32>>(&p), (Some(vec![1, 3]), false));
    }

    #[test]
    fn deleting_the_file_on_purpose_starts_afresh() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.json");
        save(&p, &1u32).unwrap();
        save(&p, &2u32).unwrap();
        fs::remove_file(&p).unwrap();
        assert_eq!(load::<u32>(&p), (None, false));
    }

    #[test]
    fn a_private_save_leaves_no_copy() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.json");
        save_without_copy(&p, &"secret").unwrap();
        save_without_copy(&p, &"").unwrap();
        for f in fs::read_dir(dir.path()).unwrap() {
            assert!(!fs::read_to_string(f.unwrap().path()).unwrap().contains("secret"));
        }
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_not_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("busy.json");
        fs::create_dir(&p).unwrap(); // opening a folder as a file fails, but not with "not found"
        assert!(read(&p).is_err());
        assert_eq!(load::<u32>(&p), (None, true));
    }
}

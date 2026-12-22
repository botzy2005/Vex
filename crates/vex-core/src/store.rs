//! Settings persistence: safe writes (see `jsonfile`) and as much as can be saved of a damaged file.

use crate::{jsonfile, settings::Settings};
use serde_json::{json, Value};
use std::{io, path::PathBuf};

pub struct SettingsStore {
    path: PathBuf,
}

#[derive(Debug)]
pub struct LoadOutcome {
    pub settings: Settings,
    /// True when an existing file could not be parsed and was moved aside.
    pub recovered_from_corrupt: bool,
    /// There was no settings file: VEX runs here for the first time.
    pub first_run: bool,
}

/// Settings from a file. One value this version does not know (a file from a newer VEX, or edited by hand) costs that
/// value only, not everything else.
pub fn parse(text: &str) -> Option<Settings> {
    let mut s = match serde_json::from_str::<Settings>(text) {
        Ok(s) => s,
        Err(_) => {
            let Ok(Value::Object(sections)) = serde_json::from_str::<Value>(text) else { return None };
            let mut s = Settings::default();
            for (section, values) in &sections {
                let Value::Object(fields) = values else { continue };
                for (name, value) in fields {
                    if let Ok(next) = s.with_patch(&json!({ section.as_str(): { name.as_str(): value } })) {
                        s = next;
                    }
                }
            }
            s
        }
    };
    s.sanitize();
    Some(s)
}

impl SettingsStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn load(&self) -> LoadOutcome {
        let (found, damaged) = jsonfile::load_with(&self.path, parse);
        LoadOutcome { first_run: found.is_none() && !damaged, settings: found.unwrap_or_default(), recovered_from_corrupt: damaged }
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        jsonfile::save(&self.path, settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let out = SettingsStore::new(dir.path().join("settings.json")).load();
        assert_eq!(out.settings, Settings::default());
        assert!(!out.recovered_from_corrupt && out.first_run);
    }

    #[test]
    fn one_unknown_value_does_not_cost_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"appearance":{"theme":"from-the-future","sizeScale":1.2},"island":{"offsetX":-40},"later":{"a":1}}"#).unwrap();
        let out = SettingsStore::new(path.clone()).load();
        assert_eq!((out.settings.appearance.theme, out.settings.island.offset_x), (Settings::default().appearance.theme, -40));
        assert_eq!(out.settings.appearance.size_scale, 1.2);
        assert!(!out.recovered_from_corrupt && !out.first_run && path.exists());
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_settings_before_the_last_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let store = SettingsStore::new(path.clone());
        let one = Settings::default().with_patch(&json!({"island": {"offsetX": 10}})).unwrap();
        store.save(&one).unwrap();
        store.save(&one.with_patch(&json!({"island": {"offsetX": 20}})).unwrap()).unwrap();
        fs::write(&path, [0u8; 9]).unwrap();
        let out = store.load();
        assert!(out.recovered_from_corrupt && !out.first_run);
        assert_eq!(out.settings, one);
    }

    #[test]
    fn settings_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let first = SettingsStore::new(path.clone());
        let changed = Settings::default()
            .with_patch(&json!({"appearance": {"theme": "light"}, "island": {"offsetX": -120}, "music": {"lyricsFontSize": 22}}))
            .unwrap();
        first.save(&changed).unwrap();

        // A brand new store instance stands in for the next app launch.
        let second = SettingsStore::new(path);
        assert_eq!(second.load().settings, changed);
    }

    #[test]
    fn corrupt_file_is_moved_aside_and_defaults_returned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ not json").unwrap();
        let out = SettingsStore::new(path.clone()).load();
        assert!(out.recovered_from_corrupt);
        assert_eq!(out.settings, Settings::default());
        assert!(dir.path().join("settings.json.corrupt").exists());
        assert!(!path.exists());
    }

    #[test]
    fn out_of_range_values_on_disk_are_sanitised_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"island":{"offsetX":999999},"appearance":{"glassOpacity":-3.0}}"#,
        )
        .unwrap();
        let s = SettingsStore::new(path).load().settings;
        assert_eq!(s.island.offset_x, 4000);
        assert_eq!(s.appearance.glass_opacity, 0.4);
    }

    #[test]
    fn save_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("settings.json"));
        store.save(&Settings::default()).unwrap();
        assert!(!dir.path().join("settings.json.tmp").exists());
    }
}

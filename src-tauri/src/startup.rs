//! "Start with Windows": the per-user `Run` registry value, read live so the switch always shows the truth.
//!
//! The registry is the only place this is stored. Nothing is copied into settings.json, because Windows lets the user
//! switch a startup app off in Task Manager or Settings, and a saved copy would then be wrong. The installer's
//! uninstall step already removes this value (it uses the same name, the product name).

use serde::Serialize;
use tauri::{AppHandle, Manager};

/// Must stay equal to `productName` in tauri.conf.json: the NSIS uninstaller deletes the value with that name.
#[cfg_attr(not(windows), allow(dead_code))]
pub const VALUE_NAME: &str = "VEX";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Startup {
    On,
    Off,
    /// VEX is registered, but the user switched it off in Task Manager or Windows Settings.
    Blocked,
    #[cfg_attr(windows, allow(dead_code))]
    Unsupported,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    /// Where settings, notes, chats and history are kept.
    data_dir: String,
}

/// The command Windows runs at sign-in. Quoted, because a user name can contain spaces.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn command_line(exe: &str) -> String {
    format!("\"{exe}\"")
}

/// What the two registry values mean. `approved` is Explorer's binary record of the user's own choice: its first byte
/// is even when the app may start and odd when it was switched off.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn interpret(run: Option<&str>, approved: Option<&[u8]>, exe: &str) -> Startup {
    let registered = run.is_some_and(|r| r.trim().trim_matches('"').eq_ignore_ascii_case(exe));
    match (registered, approved.and_then(|b| b.first())) {
        (false, _) => Startup::Off,
        (true, Some(b)) if b & 1 == 1 => Startup::Blocked,
        (true, _) => Startup::On,
    }
}

#[cfg(windows)]
use crate::startup_windows as sys;
#[cfg(not(windows))]
mod sys {
    use super::Startup;
    pub fn get() -> Result<Startup, String> {
        Ok(Startup::Unsupported)
    }
    pub fn set(_on: bool) -> Result<(), String> {
        Err("Starting with Windows is only available on Windows.".into())
    }
}

#[tauri::command]
pub fn startup_get() -> Result<Startup, String> {
    sys::get()
}

/// Turn it on or off and report what is really in effect afterwards.
#[tauri::command]
pub fn startup_set(enabled: bool) -> Result<Startup, String> {
    sys::set(enabled)?;
    sys::get()
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: app.path().app_config_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// Show VEX's own data folder in Explorer. Takes no path, so nothing else can be opened through it.
#[tauri::command]
pub fn app_open_data_dir(app: AppHandle) -> Result<(), String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    crate::launch_app(&dir.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\Ada Lovelace\AppData\Local\VEX\vex.exe";

    #[test]
    fn the_command_is_quoted_and_recognised_again() {
        let cmd = command_line(EXE);
        assert_eq!(cmd, format!("\"{EXE}\""));
        assert_eq!(interpret(Some(&cmd), None, EXE), Startup::On);
        assert_eq!(interpret(Some(&cmd.to_uppercase()), None, EXE), Startup::On, "Windows paths ignore case");
    }

    #[test]
    fn nothing_registered_or_another_copy_is_off() {
        assert_eq!(interpret(None, None, EXE), Startup::Off);
        assert_eq!(interpret(None, Some(&[3, 0]), EXE), Startup::Off);
        assert_eq!(interpret(Some(r#""D:\old\vex.exe""#), None, EXE), Startup::Off, "a stale path would not start this copy");
    }

    #[test]
    fn the_users_choice_in_task_manager_is_respected() {
        let cmd = command_line(EXE);
        assert_eq!(interpret(Some(&cmd), Some(&[2, 0, 0, 0]), EXE), Startup::On);
        assert_eq!(interpret(Some(&cmd), Some(&[6, 0, 0, 0]), EXE), Startup::On);
        assert_eq!(interpret(Some(&cmd), Some(&[3, 0, 0, 0]), EXE), Startup::Blocked);
        assert_eq!(interpret(Some(&cmd), Some(&[7, 0, 0, 0]), EXE), Startup::Blocked);
        assert_eq!(interpret(Some(&cmd), Some(&[]), EXE), Startup::On);
    }

    #[test]
    fn the_value_name_matches_what_the_uninstaller_removes() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["productName"], VALUE_NAME);
    }
}

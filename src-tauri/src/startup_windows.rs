//! The registry side of "Start with Windows". Only ever touches the current user's hive and only the value named VEX.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, REG_ROUTINE_FLAGS};

use crate::startup::{command_line, interpret, Startup, VALUE_NAME};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Explorer records apps the user switched off in Task Manager.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn missing(e: WIN32_ERROR) -> bool {
    e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND
}

fn read(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Result<Option<Vec<u8>>, String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 1024u32;
    loop {
        let mut buf = vec![0u8; size as usize];
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, kind, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
        if r == ERROR_SUCCESS {
            buf.truncate(size as usize);
            return Ok(Some(buf));
        }
        if missing(r) {
            return Ok(None);
        }
        if r != ERROR_MORE_DATA || size as usize <= buf.len() {
            return Err(format!("Windows could not read the startup list ({}).", r.0));
        }
    }
}

fn utf16(bytes: &[u8]) -> String {
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string()
}

fn delete(key: &str, name: &str) -> Result<(), String> {
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    if r == ERROR_SUCCESS || missing(r) {
        Ok(())
    } else {
        Err(format!("Windows could not change the startup list ({}).", r.0))
    }
}

fn write(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<(), String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, PCWSTR(name.as_ptr()), kind.0, Some(data.as_ptr().cast()), data.len() as u32) };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("Windows could not change the startup list ({}).", r.0))
    }
}

fn exe() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| format!("VEX could not find its own program file: {e}"))
}

fn get_named(name: &str, exe: &str) -> Result<Startup, String> {
    let run = read(RUN, name, RRF_RT_REG_SZ)?.map(|b| utf16(&b));
    let approved = read(APPROVED, name, RRF_RT_REG_BINARY)?;
    Ok(interpret(run.as_deref(), approved.as_deref(), exe))
}

fn set_named(name: &str, exe: &str, on: bool) -> Result<(), String> {
    if on {
        let data: Vec<u8> = command_line(exe).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        write(RUN, name, REG_SZ, &data)?;
    } else {
        delete(RUN, name)?;
    }
    // Turning the switch on is the user's newest decision, so an older "disabled" mark from Task Manager goes.
    delete(APPROVED, name)
}

pub fn get() -> Result<Startup, String> {
    get_named(VALUE_NAME, &exe()?)
}

pub fn set(on: bool) -> Result<(), String> {
    set_named(VALUE_NAME, &exe()?, on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::REG_BINARY;

    /// The real registry (current user only), under a name of its own so it never touches an installed VEX.
    #[test]
    fn registry_round_trip() {
        let (name, exe) = ("VEX-test-startup", r"C:\Program Files\Té st\vex.exe");
        set_named(name, exe, false).unwrap();
        assert_eq!(get_named(name, exe).unwrap(), Startup::Off);
        set_named(name, exe, true).unwrap();
        assert_eq!(get_named(name, exe).unwrap(), Startup::On);
        write(APPROVED, name, REG_BINARY, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        assert_eq!(get_named(name, exe).unwrap(), Startup::Blocked);
        set_named(name, exe, true).unwrap();
        assert_eq!(get_named(name, exe).unwrap(), Startup::On, "switching it on again clears the block");
        set_named(name, exe, false).unwrap();
        assert_eq!(get_named(name, exe).unwrap(), Startup::Off);
    }
}

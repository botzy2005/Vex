//! Reads the process list and ends processes (Win32). What may be ended is decided in `vex_core::procs`.

use std::collections::{HashMap, HashSet};
use vex_core::procs::RawProc;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetProcessTimes, IsProcessCritical, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

/// Closes the handle however the function ends.
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}

fn session(pid: u32) -> Option<u32> {
    let mut s = 0;
    unsafe { ProcessIdToSessionId(pid, &mut s) }.ok().map(|_| s)
}

/// (started, CPU time) in 100 ns units.
fn times(h: HANDLE) -> Option<(u64, u64)> {
    let mut t = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut t;
    unsafe { GetProcessTimes(h, created, exited, kernel, user) }.ok()?;
    let v = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Some((v(t[0]), v(t[2]) + v(t[3])))
}

/// Memory only this process uses, like Task Manager. Older Windows 10 only knows the whole working set.
fn memory(h: HANDLE) -> u64 {
    let mut ex = PROCESS_MEMORY_COUNTERS_EX2::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    if unsafe { GetProcessMemoryInfo(h, &mut ex as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size) }.is_ok() {
        return ex.PrivateWorkingSetSize as u64;
    }
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    match unsafe { GetProcessMemoryInfo(h, &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) } {
        Ok(()) => c.WorkingSetSize as u64,
        Err(_) => 0,
    }
}

/// Every process once: its number and file name.
fn each(mut f: impl FnMut(u32, String)) -> Result<(), String> {
    let snap = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.map_err(|e| format!("Windows did not list the running apps: {}", e.message()))?);
    let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = unsafe { Process32FirstW(snap.0, &mut e) }.is_ok();
    while more {
        f(e.th32ProcessID, text(&e.szExeFile));
        more = unsafe { Process32NextW(snap.0, &mut e) }.is_ok();
    }
    Ok(())
}

pub fn read() -> Result<Vec<RawProc>, String> {
    let mine = session(std::process::id());
    let mut out = Vec::with_capacity(400);
    each(|pid, exe| {
        let mut p = RawProc { pid, exe, ..Default::default() };
        // Protected processes refuse even this; they stay in the list without numbers.
        if let Ok(h) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map(Owned) {
            (p.started, p.cpu) = times(h.0).unwrap_or_default();
            p.mem = memory(h.0);
            p.own = mine.is_some() && session(pid) == mine;
        }
        out.push(p);
    })?;
    Ok(out)
}

/// Lower-case file names of everything running. Cheap: no process is opened.
pub fn names() -> Result<HashSet<String>, String> {
    let mut out = HashSet::new();
    each(|_, exe| {
        out.insert(exe.to_lowercase());
    })?;
    Ok(out)
}

/// The same for the user's own session only.
pub fn own_names() -> Result<HashSet<String>, String> {
    let mine = session(std::process::id());
    let mut out = HashSet::new();
    each(|pid, exe| {
        if mine.is_some() && session(pid) == mine {
            out.insert(exe.to_lowercase());
        }
    })?;
    Ok(out)
}

/// End exactly the process that was listed: the same pid with the same start time, and never one Windows calls critical.
pub fn end(p: &RawProc) -> Result<(), String> {
    let h = Owned(unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, p.pid) }.map_err(|e| e.message())?);
    if times(h.0).map(|t| t.0) != Some(p.started) {
        return Ok(()); // it has ended already and something else has its number now
    }
    let mut critical = BOOL(0);
    if unsafe { IsProcessCritical(h.0, &mut critical) }.is_err() || critical.as_bool() {
        return Err("Windows needs this process.".into());
    }
    unsafe { TerminateProcess(h.0, 1) }.map_err(|e| e.message())
}

/// What a program calls itself ("Google Chrome" for chrome.exe), from its version information.
pub fn describe(pid: u32) -> Option<String> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    let h = Owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) }.ok()?;
    path[(len as usize).min(path.len() - 1)] = 0;
    let file = PCWSTR(path.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        // u32s, so the block is aligned for the structures inside it.
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(file, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| {
            let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
            let (mut at, mut n) = (std::ptr::null_mut(), 0u32);
            (VerQueryValueW(data.as_ptr().cast(), PCWSTR(key.as_ptr()), &mut at, &mut n).as_bool() && !at.is_null() && n > 0).then_some((at, n as usize))
        };
        let (lang, n) = query(r"\VarFileInfo\Translation")?;
        if n < 4 {
            return None;
        }
        let [language, codepage] = *(lang as *const [u16; 2]);
        let (s, n) = query(&format!(r"\StringFileInfo\{language:04x}{codepage:04x}\FileDescription"))?;
        let name = text(std::slice::from_raw_parts(s as *const u16, n)).trim().chars().take(60).collect::<String>();
        (!name.is_empty()).then_some(name)
    }
}

pub fn pids(procs: &[RawProc]) -> HashMap<String, u32> {
    procs.iter().filter(|p| p.started != 0).map(|p| (p.exe.to_lowercase(), p.pid)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_listed_with_real_numbers() {
        let me = std::process::id();
        let list = read().unwrap();
        let p = list.iter().find(|p| p.pid == me).expect("the test itself is running");
        assert!(p.own && p.started > 0 && p.mem > 100_000, "{p:?}");
        assert!(list.len() > 5);
        let me = p.exe.to_lowercase();
        assert!(names().unwrap().contains(&me) && own_names().unwrap().contains(&me));
    }

    #[test]
    fn ends_the_listed_process_and_not_one_that_took_its_number() {
        let mut child = std::process::Command::new("cmd.exe").args(["/c", "ping -n 60 127.0.0.1 >nul"]).spawn().unwrap();
        let p = read().unwrap().into_iter().find(|p| p.pid == child.id()).expect("the child is listed");
        assert_eq!(p.exe.to_lowercase(), "cmd.exe");
        end(&RawProc { started: p.started + 1, ..p.clone() }).unwrap();
        assert!(child.try_wait().unwrap().is_none(), "a different start time is a different process");
        end(&p).unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(1));
    }

    #[test]
    fn a_windows_program_says_what_it_is_called() {
        let mut child = std::process::Command::new("cmd.exe").args(["/c", "ping -n 60 127.0.0.1 >nul"]).spawn().unwrap();
        let name = describe(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert!(name.as_deref().is_some_and(|n| n.contains("Windows")), "{name:?}");
    }
}

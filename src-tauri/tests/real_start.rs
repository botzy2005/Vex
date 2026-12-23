//! Starts the real VEX on a real Windows desktop, uses it through its shortcuts and looks at the screen.
//!
//! It begins with empty settings and presses keys, so it runs only on a build machine (`CI` is set) and only when asked
//! for: `cargo test -p vex --test real_start -- --ignored --nocapture`. The pictures are printed as base64 lines.
#![cfg(windows)]

use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SPACE, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, SetCursorPos, SM_CXSCREEN, SM_CYSCREEN};

#[allow(dead_code)]
#[path = "../src/screenshot_windows.rs"]
mod screen;

const NO_WINDOW: u32 = 0x0800_0000;

struct Running(Vec<Child>);
impl Drop for Running {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn press(keys: &[u16]) {
    unsafe {
        for k in keys {
            keybd_event(*k as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
            wait(20);
        }
        for k in keys.iter().rev() {
            keybd_event(*k as u8, 0, KEYEVENTF_KEYUP, 0);
            wait(20);
        }
    }
}

/// The visible windows of a process: title and place.
fn windows_of(pid: u32) -> Vec<(String, RECT)> {
    struct Look(u32, Vec<(String, RECT)>);
    unsafe extern "system" fn each(h: HWND, p: LPARAM) -> BOOL {
        let look = &mut *(p.0 as *mut Look);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == look.0 && IsWindowVisible(h).as_bool() {
            let mut t = [0u16; 128];
            let n = GetWindowTextW(h, &mut t);
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            if r.right > r.left && r.bottom > r.top {
                look.1.push((String::from_utf16_lossy(&t[..n as usize]), r));
            }
        }
        true.into()
    }
    let mut look = Look(pid, Vec::new());
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut look as *mut _ as isize)) };
    look.1
}

fn appears(pid: u32, title: &str, most: u64) -> Option<Duration> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(most) {
        if windows_of(pid).iter().any(|w| w.0 == title) {
            return Some(t.elapsed());
        }
        wait(5);
    }
    None
}

/// VEX and everything it started: processes, private memory in MB, processor time in ms.
fn cost(root: u32) -> (usize, u64, u64) {
    let mut parents = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            parents.insert(e.th32ProcessID, e.th32ParentProcessID);
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    let ours = |mut p: u32| (0..8).any(|_| p == root || { p = *parents.get(&p).unwrap_or(&0); p == root });
    let (mut n, mut mem, mut cpu) = (0, 0, 0);
    for pid in parents.keys().copied().filter(|p| ours(*p)) {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { continue };
            let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
            let _ = GetProcessMemoryInfo(h, &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size_of_val(&m) as u32);
            let (mut a, mut b, mut kernel, mut user) = Default::default();
            let _ = GetProcessTimes(h, &mut a, &mut b, &mut kernel, &mut user);
            let ms = |f: windows::Win32::Foundation::FILETIME| (((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) / 10_000;
            (n, mem, cpu) = (n + 1, mem + m.PrivateUsage as u64, cpu + ms(kernel) + ms(user));
            let _ = CloseHandle(h);
        }
    }
    (n, mem >> 20, cpu)
}

fn picture(name: &str) {
    let r = unsafe { vex_core::screenshot::Rect { x: 0, y: 0, w: GetSystemMetrics(SM_CXSCREEN) as u32, h: GetSystemMetrics(SM_CYSCREEN) as u32 } };
    match screen::capture_rect(&r).and_then(|i| vex_core::screenshot::encode_jpeg(&i, 88)) {
        Ok(jpg) => {
            let text = STANDARD.encode(jpg);
            for part in text.as_bytes().chunks(8000) {
                println!("PICTURE {name} {}", std::str::from_utf8(part).unwrap());
            }
        }
        Err(e) => println!("PICTURE FAILED {name}: {e}"),
    }
}

#[test]
#[ignore = "starts VEX with empty settings and presses keys; for a build machine"]
fn vex_starts_and_answers_its_shortcuts() {
    if std::env::var_os("CI").is_none() {
        println!("REAL START: skipped, this is not a build machine");
        return;
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let vite = |args: &[&str]| {
        let mut c = Command::new("node");
        c.arg(root.join("node_modules/vite/bin/vite.js")).args(args).current_dir(&root).stdout(Stdio::null()).creation_flags(NO_WINDOW);
        c
    };
    // The pages as they are shipped, at the address a development build looks for them.
    let pages = std::env::temp_dir().join("vex-real-start");
    let out = pages.to_str().unwrap();
    assert!(vite(&["build", "--outDir", out, "--emptyOutDir"]).status().unwrap().success());
    let mut all = Running(vec![vite(&["preview", "--outDir", out, "--port", "1420", "--strictPort"]).spawn().unwrap()]);
    for _ in 0..200 {
        if std::net::TcpStream::connect("localhost:1420").is_ok() {
            break;
        }
        wait(50);
    }

    let start = |pipe: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_vex"));
        c.creation_flags(NO_WINDOW).stderr(if pipe { Stdio::piped() } else { Stdio::null() });
        c.spawn().unwrap()
    };
    let t = Instant::now();
    let mut vex = start(true);
    let pid = vex.id();
    let err = vex.stderr.take().unwrap();
    let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let hear = said.clone();
    std::thread::spawn(move || {
        BufReader::new(err).lines().map_while(Result::ok).for_each(|l| {
            println!("REAL START says: {l}");
            hear.lock().unwrap().push_str(&l);
        })
    });
    all.0.push(vex);

    assert!(appears(pid, "VEX", 60_000).is_some(), "the island never came");
    println!("REAL START: the island is on the screen {} ms after the start (the first ever on this machine)", t.elapsed().as_millis());
    let mut failed = Vec::new();
    let mut expect = |what: &str, title: &str, most: u64| match appears(pid, title, most) {
        Some(d) => println!("REAL START: {what} after {} ms", d.as_millis()),
        None => {
            println!("REAL START: {what} DID NOT COME; there are {:?}", windows_of(pid));
            failed.push(what.to_string());
        }
    };
    expect("the introduction", "Welcome to VEX", 15_000);
    wait(6000);
    picture("welcome");
    press(&[VK_ESCAPE.0]);
    wait(9000);
    let (n, mem, cpu) = cost(pid);
    wait(10_000);
    let (_, _, later) = cost(pid);
    println!("REAL START: at rest {n} processes, {mem} MB private, {} ms of processor time in 10 s", later - cpu);
    picture("island");

    let (ctrl, alt) = (VK_CONTROL.0, VK_MENU.0);
    press(&[ctrl, alt, b'I' as u16]);
    wait(1500);
    picture("expanded");
    press(&[ctrl, alt, b'I' as u16]);
    wait(600);

    press(&[alt, VK_SPACE.0]);
    expect("the launcher", "VEX Launcher", 5000);
    wait(1200);
    for k in b"NOTE" {
        press(&[*k as u16]);
    }
    wait(1500);
    picture("launcher");
    press(&[VK_ESCAPE.0]);
    wait(700);
    press(&[alt, VK_SPACE.0]);
    expect("the launcher again", "VEX Launcher", 5000);
    wait(300);
    press(&[VK_ESCAPE.0]);
    wait(700);

    // Starting it again opens Settings in the VEX that is already there.
    let _ = start(false).wait();
    expect("the settings", "VEX Settings", 10_000);
    wait(2500);
    picture("settings");

    let _ = unsafe { SetCursorPos(500, 500) };
    press(&[alt, b'L' as u16]);
    wait(2500);
    picture("lens-select");
    press(&[VK_TAB.0]);
    wait(300);
    press(&[VK_RETURN.0]);
    expect("Lens", "VEX Lens", 10_000);
    wait(7000);
    picture("lens");
    let (n, mem, _) = cost(pid);
    println!("REAL START: with everything open {n} processes, {mem} MB private");
    press(&[VK_ESCAPE.0]);
    wait(500);

    // The processes that draw VEX's pages die: the pages come back by themselves.
    let kill = "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | Where-Object { $_.CommandLine -like '*--type=renderer*' -and $_.CommandLine -like '*com.vex.desktop*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force; 'ended ' + $_.ProcessId }";
    let done = Command::new("powershell").args(["-NoProfile", "-Command", kill]).creation_flags(NO_WINDOW).output().unwrap();
    println!("REAL START: {}", String::from_utf8_lossy(&done.stdout).replace(['\r', '\n'], " "));
    wait(6000);
    press(&[ctrl, alt, b'I' as u16]);
    wait(1500);
    picture("came-back");
    if !said.lock().unwrap().contains("the island page has ended; bringing it back: true") {
        println!("REAL START: the end of the island's page WAS NOT NOTICED");
        failed.push("the island after its page died".into());
    }
    if let Some(dir) = std::env::var_os("APPDATA") {
        println!("REAL START: vex.log\n{}", std::fs::read_to_string(std::path::Path::new(&dir).join("com.vex.desktop/vex.log")).unwrap_or_default());
    }
    assert!(all.0[1].try_wait().unwrap().is_none(), "VEX is no longer running");

    // Every later start, which is what people live with.
    for n in 2..=4 {
        let mut old = all.0.pop().unwrap();
        let _ = old.kill();
        let _ = old.wait();
        wait(3000);
        let t = Instant::now();
        let mut vex = start(true);
        let (pid, err) = (vex.id(), vex.stderr.take().unwrap());
        all.0.push(vex);
        std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).for_each(|l| println!("REAL START {n} says: {l}")));
        match appears(pid, "VEX", 30_000) {
            Some(_) => println!("REAL START {n}: the island is on the screen {} ms after the start", t.elapsed().as_millis()),
            None => failed.push(format!("start {n}")),
        }
        wait(6000);
        if n == 2 {
            if windows_of(pid).iter().any(|w| w.0 == "Welcome to VEX") {
                failed.push("the introduction came back".into());
            }
            picture("second-start");
        }
    }
    assert!(failed.is_empty(), "missing: {failed:?}");
}

//! Windows side of the Quick Launcher: finding installed apps, starting things, and app icons.
//!
//! Nothing here builds a shell command line. Every process is started with `Command::arg`, and the
//! only values that ever reach `explorer.exe` are paths that exist, Store app ids that pass a strict
//! character allowlist, and https URLs built by `vex_core::launcher::commands::web_search_url`.
//!
//! Compiled by Windows CI only; this code has not been run on a real PC yet.

use base64::Engine;
use std::{
    ffi::c_void,
    fs,
    io::Read,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use vex_core::{
    clipboard::RawImage,
    launcher::{files::{kind_of, FileEntry}, AppEntry, AppKind},
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ},
        Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
        System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ},
        System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END},
        UI::{
            Shell::{
                IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName, SHGetFileInfoW, ShellExecuteW, ShellLink, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
            },
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO, SW_SHOWNORMAL},
        },
    },
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const STORE_PREFIX: &str = "shell:AppsFolder\\";

// ---------------------------------------------------------------- discovery

fn start_menu_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(var) {
            roots.push(PathBuf::from(base).join("Microsoft\\Windows\\Start Menu\\Programs"));
        }
    }
    roots
}

fn skip_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("uninstall") || n.starts_with("readme") || n.ends_with(" help") || n.ends_with(" documentation")
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<AppEntry>) {
    if depth > 5 {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            walk(&path, depth + 1, out);
            continue;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ext != "lnk" && ext != "url" {
            continue;
        }
        let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
        let name: String = stem.chars().filter(|c| !c.is_control()).take(100).collect();
        if name.is_empty() || skip_name(&name) {
            continue;
        }
        out.push(AppEntry { id: path.to_string_lossy().into_owned(), name, kind: AppKind::Desktop });
    }
}

/// Run PowerShell with a fixed script (no user input in it), hidden, with a time limit.
fn run_powershell(script: &str, limit: Duration) -> Option<String> {
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => return None,
        }
    }
    let bytes = reader.join().ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some(text.trim_start_matches('\u{feff}').to_string())
}

/// App user model ids look like `Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`.
fn valid_aumid(id: &str) -> bool {
    id.contains('!') && id.len() <= 200 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '!'))
}

fn store_apps() -> Vec<AppEntry> {
    let script = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-StartApps | ForEach-Object { $_.AppID + \"`t\" + $_.Name }";
    let Some(text) = run_powershell(script, Duration::from_secs(20)) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (id, name) = line.split_once('\t')?;
            let (id, name) = (id.trim(), name.trim());
            let name: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
            (!name.is_empty() && valid_aumid(id)).then(|| AppEntry { id: format!("{STORE_PREFIX}{id}"), name, kind: AppKind::Store })
        })
        .collect()
}

pub fn discover_apps() -> Vec<AppEntry> {
    let mut apps = Vec::new();
    for root in start_menu_roots() {
        walk(&root, 0, &mut apps);
    }
    apps.extend(store_apps());
    // One entry per name; the first one found (user shortcuts, then common ones, then Store) wins.
    let mut seen = std::collections::HashSet::new();
    apps.retain(|a| seen.insert(a.name.to_lowercase()));
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

// ---------------------------------------------------------------- starting things

fn explorer(arg: impl AsRef<std::ffi::OsStr>) -> Result<(), String> {
    Command::new("explorer.exe").arg(arg).spawn().map(|_| ()).map_err(|e| format!("Windows could not open it: {e}"))
}

pub fn launch_app(app: &AppEntry) -> Result<(), String> {
    match app.kind {
        AppKind::Desktop => {
            let p = Path::new(&app.id);
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ext != "lnk" && ext != "url" {
                return Err("That is not an app shortcut.".into());
            }
            if !p.is_file() {
                return Err(format!("{} is no longer installed.", app.name));
            }
            explorer(p)
        }
        AppKind::Store => {
            let aumid = app.id.strip_prefix(STORE_PREFIX).ok_or("That is not a Store app id.")?;
            if !valid_aumid(aumid) {
                return Err("That Store app id is not valid.".into());
            }
            explorer(&app.id)
        }
    }
}

/// The same start menu shortcuts as `launch_app`, with Windows' own question for administrator rights.
pub fn run_as_admin(app: &AppEntry) -> Result<(), String> {
    let p = Path::new(&app.id);
    if app.kind != AppKind::Desktop || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) || !p.is_file() {
        return Err("Windows cannot start this app as administrator.".into());
    }
    let file = wide(p.as_os_str());
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let r = unsafe { ShellExecuteW(None, windows::core::w!("runas"), PCWSTR(file.as_ptr()), None, None, SW_SHOWNORMAL) };
    // Above 32 means started; 5 is also what "No" to the question gives.
    match r.0 as usize {
        33.. => Ok(()),
        5 => Err(format!("{} was not started as administrator.", app.name)),
        n => Err(format!("Windows could not start {} (code {n}).", app.name)),
    }
}

pub fn open_path(p: &Path) -> Result<(), String> {
    explorer(p)
}

pub fn reveal(p: &Path) -> Result<(), String> {
    Command::new("explorer.exe").arg(format!("/select,{}", p.display())).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// `https`, and plain `http` only for a link the user wrote into a routine (checked by `vex_core::routines`).
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Only web links are opened.".into());
    }
    explorer(url)
}

pub fn open_windows_settings() -> Result<(), String> {
    explorer("ms-settings:")
}

/// `id` is looked up in the fixed list; the address comes from there.
pub fn open_settings_page(id: &str) -> Result<(), String> {
    explorer(vex_core::launcher::catalog::windows_uri(id).ok_or("That settings page does not exist.")?)
}

pub fn lock() -> Result<(), String> {
    // SAFETY: no arguments.
    unsafe { windows::Win32::System::Shutdown::LockWorkStation() }.map_err(|e| format!("Windows did not lock: {}", e.message()))
}

// ---------------------------------------------------------------- recent documents

/// Documents opened lately, newest first, from the shortcuts Windows keeps for its own Recent list.
pub fn recent_files() -> Vec<FileEntry> {
    let Some(dir) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Microsoft\\Windows\\Recent")) else { return Vec::new() };
    let mut links: Vec<(u64, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs(), e.path())))
        .collect();
    links.sort_by_key(|l| std::cmp::Reverse(l.0));
    let mut out: Vec<FileEntry> = Vec::new();
    for (at, link) in links.into_iter().take(80) {
        let Some(path) = link_target(&link) else { continue };
        // Only what is on this PC: asking whether a network file exists can hang for a long time.
        if path.as_bytes().get(1) != Some(&b':') || out.iter().any(|f| f.path.eq_ignore_ascii_case(&path)) {
            continue;
        }
        let p = Path::new(&path);
        let (Ok(meta), Some(name)) = (p.metadata(), p.file_name()) else { continue };
        let name = name.to_string_lossy().into_owned();
        if !meta.is_dir() {
            out.push(FileEntry { kind: kind_of(&name, false), path, name, modified: at });
        }
        if out.len() >= 40 {
            break;
        }
    }
    out
}

fn link_target(link: &Path) -> Option<String> {
    let wide = wide(link.as_os_str());
    let mut buf = [0u16; 1024];
    // SAFETY: COM is initialised on this thread; the strings are NUL-terminated and outlive the calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;
        shell.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
    }
    let n = buf.iter().position(|c| *c == 0)?;
    (n > 0).then(|| String::from_utf16_lossy(&buf[..n]))
}

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// The calling thread gives way to everything else, disk included, until the guard is dropped.
pub struct Quietly(());
impl Quietly {
    pub fn begin() -> Self {
        // SAFETY: applies to the current thread only.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        Self(())
    }
}
impl Drop for Quietly {
    fn drop(&mut self) {
        // SAFETY: as above.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    }
}

// ---------------------------------------------------------------- icons

/// What the shell draws for something: its icon, or a thumbnail of what is inside (pictures, videos, PDFs).
pub fn shell_image(name: &std::ffi::OsStr, edge: i32, thumbnail: bool) -> Option<RawImage> {
    let name = wide(name);
    let flags = if thumbnail { SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK } else { SIIGBF_ICONONLY };
    // SAFETY: COM is initialised on this thread, the name is NUL-terminated, and the bitmap is released below.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        let bmp = item.GetImage(SIZE { cx: edge, cy: edge }, flags).ok()?;
        let image = bitmap_rgba(bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        image
    }
}

/// A 32-bit bitmap from the shell: BGRA with the colours already multiplied by the transparency.
unsafe fn bitmap_rgba(bmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<RawImage> {
    let mut bm = BITMAP::default();
    let n = GetObjectW(HGDIOBJ(bmp.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut c_void));
    if n == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 2048 || bm.bmHeight > 2048 {
        return None;
    }
    let screen = GetDC(None);
    if screen.is_invalid() {
        return None;
    }
    let px = read_bits(screen, bmp, bm.bmWidth, bm.bmHeight);
    ReleaseDC(None, screen);
    let mut px = px?;
    let opaque = bm.bmBitsPixel < 32 || px.chunks_exact(4).all(|p| p[3] == 0);
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        match p[3] {
            _ if opaque => p[3] = 255,
            0 | 255 => {}
            a => p[..3].iter_mut().for_each(|c| *c = (u32::from(*c) * 255 / u32::from(a)).min(255) as u8),
        }
    }
    Some(RawImage { width: bm.bmWidth as u32, height: bm.bmHeight as u32, rgba: px })
}

/// An app's icon as a small PNG data URL.
pub fn app_icon(app: &AppEntry) -> Option<String> {
    let img = match app.kind {
        AppKind::Desktop => icon_rgba(Path::new(&app.id)),
        AppKind::Store => shell_image(app.id.as_ref(), 48, false),
    }?;
    let png = vex_core::clipboard::image::encode_png(&img).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

fn read_bits(hdc: windows::Win32::Graphics::Gdi::HDC, bmp: windows::Win32::Graphics::Gdi::HBITMAP, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: `buf` holds w*h*4 bytes, which is what a 32-bit top-down DIB of this size needs.
    let lines = unsafe { GetDIBits(hdc, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS) };
    (lines != 0).then_some(buf)
}

fn icon_rgba(path: &Path) -> Option<RawImage> {
    let wide = wide(path.as_os_str());
    // SAFETY: plain Win32 calls with valid, NUL-terminated and correctly sized arguments; every GDI
    // object and the icon handle created here is released before returning.
    unsafe {
        // The shell wants COM on the calling thread; "already initialised" results are fine.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut info = SHFILEINFOW::default();
        let got = SHGetFileInfoW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if got == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let hicon = info.hIcon;
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii).is_err() {
            let _ = DestroyIcon(hicon);
            return None;
        }
        let result = (|| {
            let mut bm = BITMAP::default();
            let n = GetObjectW(HGDIOBJ(ii.hbmColor.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut c_void));
            if n == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 256 || bm.bmHeight > 256 {
                return None;
            }
            let (w, h) = (bm.bmWidth, bm.bmHeight);
            let screen = GetDC(None);
            if screen.is_invalid() {
                return None;
            }
            let color = read_bits(screen, ii.hbmColor, w, h);
            let mask = read_bits(screen, ii.hbmMask, w, h);
            ReleaseDC(None, screen);
            let mut px = color?;
            let has_alpha = px.chunks_exact(4).any(|p| p[3] != 0);
            for (i, p) in px.chunks_exact_mut(4).enumerate() {
                p.swap(0, 2); // BGRA -> RGBA
                if !has_alpha {
                    // Old-style icon: transparency lives in the mask (black = opaque).
                    let opaque = mask.as_ref().is_none_or(|m| m[i * 4] == 0);
                    p[3] = if opaque { 255 } else { 0 };
                }
            }
            Some(RawImage { width: w as u32, height: h as u32, rgba: px })
        })();
        let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
        let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        let _ = DestroyIcon(hicon);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_ids_are_checked_strictly() {
        assert!(valid_aumid("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!valid_aumid("NoBang"));
        assert!(!valid_aumid("x!y & calc.exe"));
        assert!(!valid_aumid("x!y\"z"));
        assert!(!valid_aumid(&format!("a!{}", "b".repeat(300))));
    }

    #[test]
    fn a_shortcut_leads_to_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let (file, link) = (dir.path().join("plan.txt"), dir.path().join("plan.txt.lnk"));
        fs::write(&file, "x").unwrap();
        let (f, l) = (wide(file.as_os_str()), wide(link.as_os_str()));
        // SAFETY: as in `link_target`.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            shell.SetPath(PCWSTR(f.as_ptr())).unwrap();
            shell.cast::<IPersistFile>().unwrap().Save(PCWSTR(l.as_ptr()), true).unwrap();
        }
        assert!(Path::new(&link_target(&link).unwrap()).ends_with("plan.txt"));
        assert_eq!(link_target(&file), None);
    }

    #[test]
    fn the_shell_draws_an_icon() {
        let exe = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        let img = shell_image(exe.as_os_str(), 48, false).unwrap();
        assert!(img.width > 0 && img.rgba.chunks_exact(4).any(|p| p[3] != 0));
        assert!(shell_image("C:\\no such file.xyz".as_ref(), 48, true).is_none());
    }

    #[test]
    fn uninstallers_and_readmes_are_skipped() {
        assert!(skip_name("Uninstall Foo"));
        assert!(skip_name("Readme"));
        assert!(!skip_name("Visual Studio Code"));
    }

    #[test]
    fn only_web_urls_open() {
        assert!(open_url("file:///c:/windows/system32/cmd.exe").is_err());
    }

    /// Search over what this Windows really has: its installed apps, and files in a folder.
    #[test]
    fn real_apps_and_files_are_found() {
        use vex_core::{
            launcher::{files, search::{search, Filter, Inputs}, store::LauncherState},
            settings::Launcher,
        };
        let begun = Instant::now();
        let apps = discover_apps();
        println!("REAL SEARCH: {} apps in {:?}", apps.len(), begun.elapsed());
        assert!(!apps.is_empty(), "every Windows has something in its Start menu");
        assert!(apps.iter().all(|a| !a.id.is_empty() && !a.name.trim().is_empty()));

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Quarterly budget.xlsx"), "x").unwrap();
        let files = files::scan(&[dir.path().to_path_buf()], files::ScanLimits::default()).entries;
        let (settings, state) = (Launcher::default(), LauncherState::default());
        let run = |q: &str| {
            let i = Inputs { settings: &settings, state: &state, apps: &apps, apps_ready: true, files: &files, routines: &[], recent_files: &[], widgets: &[], clips: None };
            search(q, Filter::All, &i)
        };
        for a in apps.iter().take(25) {
            assert!(run(&a.name).iter().any(|r| r.title == a.name), "{} is installed but not found", a.name);
        }
        assert!(run("budget").iter().any(|r| r.title == "Quarterly budget.xlsx"));
        for f in recent_files() {
            assert!(Path::new(&f.path).is_absolute(), "{}", f.path);
        }
    }
}

//! Pure rules for the "Running apps" widget: turn two raw process lists into CPU % and memory per app, and decide what may
//! be ended. The Windows side (`procs_windows.rs` in the shell) only reads the list and ends processes.

use serde::Serialize;
use std::collections::HashMap;

/// One process as Windows reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawProc {
    pub pid: u32,
    /// The executable's file name, e.g. `chrome.exe`.
    pub exe: String,
    /// When it started: a pid is reused, a pid with its start time is not.
    pub started: u64,
    /// CPU time used so far, in 100 ns units.
    pub cpu: u64,
    pub mem: u64,
    /// Belongs to the signed-in user's own session (services and other users' programs do not).
    pub own: bool,
}

/// The processes of one program, added up.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    pub exe: String,
    /// What the program calls itself; the file name without `.exe` until that is known.
    pub name: String,
    pub count: usize,
    /// Share of the whole PC, one decimal. None until two readings exist.
    pub cpu_percent: Option<f32>,
    pub mem_bytes: u64,
    pub can_end: bool,
}

/// CPU time per process at the last reading.
pub type Before = HashMap<(u32, u64), u64>;

pub fn remember(procs: &[RawProc]) -> Before {
    procs.iter().map(|p| ((p.pid, p.started), p.cpu)).collect()
}

/// Ending one of these signs the user out, stops Windows, or takes the desktop away.
const KEEP: [&str; 26] = [
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe", "explorer.exe", "sihost.exe",
    "taskhostw.exe", "ctfmon.exe", "conhost.exe", "runtimebroker.exe", "dllhost.exe", "shellexperiencehost.exe", "startmenuexperiencehost.exe", "searchhost.exe", "logonui.exe", "applicationframehost.exe",
    "msmpeng.exe", "memory compression",
];

/// VEX itself is on the list too: it is closed from its own menu, not by its own widget.
pub fn may_end(exe: &str, own_exe: &str) -> bool {
    let e = exe.to_lowercase();
    !e.is_empty() && !KEEP.contains(&e.as_str()) && e != own_exe.to_lowercase() && e != "vex.exe"
}

/// Add processes up by program. `elapsed_ms` is the time since `before`, `cores` the number of logical processors.
pub fn group(procs: &[RawProc], before: Option<&Before>, elapsed_ms: u64, cores: usize, own_exe: &str) -> Vec<App> {
    let capacity = elapsed_ms as f64 * 10_000.0 * cores.max(1) as f64;
    let mut by: HashMap<String, (App, u64, bool)> = HashMap::new();
    for p in procs {
        // Pid 0 is Windows' "idle" entry: the time nothing was running.
        if p.pid == 0 || p.exe.is_empty() {
            continue;
        }
        let (app, used, own) = by.entry(p.exe.to_lowercase()).or_insert_with(|| {
            let name = p.exe.strip_suffix(".exe").or_else(|| p.exe.strip_suffix(".EXE")).unwrap_or(&p.exe).to_string();
            (App { exe: p.exe.clone(), name, count: 0, cpu_percent: None, mem_bytes: 0, can_end: false }, 0, false)
        });
        app.count += 1;
        app.mem_bytes += p.mem;
        *own |= p.own;
        // A process that started since the last reading used all of its time in this interval.
        let was = before.and_then(|b| b.get(&(p.pid, p.started))).copied().unwrap_or(0);
        *used += p.cpu.saturating_sub(was);
    }
    let mut out: Vec<App> = by
        .into_values()
        .map(|(mut a, used, own)| {
            if before.is_some() && capacity > 0.0 {
                a.cpu_percent = Some(((used as f64 / capacity * 1000.0).round() / 10.0).clamp(0.0, 100.0) as f32);
            }
            a.can_end = own && may_end(&a.exe, own_exe);
            a
        })
        .collect();
    out.sort_by(|a, b| b.mem_bytes.cmp(&a.mem_bytes).then_with(|| a.exe.cmp(&b.exe)));
    out
}

/// The apps worth showing: the biggest by memory and the busiest by CPU, so sorting either way in the page is right.
pub fn busiest(apps: Vec<App>, n: usize) -> Vec<App> {
    let mut cpu: Vec<usize> = (0..apps.len()).collect();
    cpu.sort_by(|a, b| apps[*b].cpu_percent.unwrap_or(0.0).total_cmp(&apps[*a].cpu_percent.unwrap_or(0.0)));
    let keep: std::collections::HashSet<usize> = cpu.into_iter().take(n).chain(0..n.min(apps.len())).collect();
    apps.into_iter().enumerate().filter(|(i, _)| keep.contains(i)).map(|(_, a)| a).collect()
}

/// GPU load the way Task Manager shows it: the busiest engine. Windows reports one value per process and engine, named
/// like `pid_1234_luid_0x0_0xD1_phys_0_eng_3_engtype_3D`; the processes sharing an engine are added up.
pub fn gpu_percent<'a>(engines: impl IntoIterator<Item = (&'a str, f64)>) -> Option<u8> {
    let mut by: HashMap<&str, f64> = HashMap::new();
    for (name, value) in engines {
        let engine = name.find("luid_").map_or(name, |i| &name[i..]);
        if value.is_finite() && value >= 0.0 {
            *by.entry(engine).or_default() += value;
        }
    }
    by.into_values().max_by(f64::total_cmp).map(|v| v.round().clamp(0.0, 100.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, exe: &str, cpu: u64, mem: u64) -> RawProc {
        RawProc { pid, exe: exe.into(), started: 1, cpu, mem, own: true }
    }

    #[test]
    fn processes_of_one_program_are_added_up() {
        let a = [p(1, "chrome.exe", 0, 100), p(2, "Chrome.exe", 1_000_000, 50), p(3, "notes.exe", 5, 400), p(0, "[System Process]", 9, 9)];
        // One second on two cores is 20,000,000 units; chrome uses 4,000,000 of them.
        let b = [p(1, "chrome.exe", 1_000_000, 100), p(2, "Chrome.exe", 4_000_000, 50), p(3, "notes.exe", 5, 400), p(0, "[System Process]", 99, 9)];
        let g = group(&b, Some(&remember(&a)), 1000, 2, "vex.exe");
        assert_eq!(g.iter().map(|a| (a.name.as_str(), a.count, a.cpu_percent, a.mem_bytes)).collect::<Vec<_>>(), [("notes", 1, Some(0.0), 400), ("chrome", 2, Some(20.0), 150)]);
        assert!(group(&b, None, 0, 2, "").iter().all(|a| a.cpu_percent.is_none()), "no rate from a single reading");
        assert!(group(&b, Some(&remember(&a)), 0, 2, "").iter().all(|a| a.cpu_percent.is_none()), "nor from no elapsed time");
    }

    #[test]
    fn a_reused_pid_is_a_new_process() {
        let old = [p(7, "a.exe", 90_000_000, 1)];
        let new = [RawProc { started: 2, ..p(7, "a.exe", 1_000_000, 1) }];
        assert_eq!(group(&new, Some(&remember(&old)), 1000, 1, "")[0].cpu_percent, Some(10.0));
    }

    #[test]
    fn windows_itself_and_vex_cannot_be_ended() {
        for no in ["csrss.exe", "CSRSS.EXE", "svchost.exe", "explorer.exe", "System", "vex.exe", "VEX.exe", "vex-dev.exe", ""] {
            assert!(!may_end(no, "vex-dev.exe"), "{no}");
        }
        assert!(may_end("chrome.exe", "vex.exe"));
        let service = RawProc { own: false, ..p(9, "backup.exe", 0, 1) };
        assert!(!group(&[service], None, 0, 1, "")[0].can_end, "nor programs of another session");
        assert!(KEEP.iter().all(|k| *k == k.to_lowercase()));
    }

    #[test]
    fn the_short_list_holds_the_biggest_and_the_busiest() {
        let procs: Vec<RawProc> = (1..=30).map(|i| p(i, &format!("p{i}.exe"), u64::from(31 - i) * 100_000, u64::from(i))).collect();
        let g = busiest(group(&procs, Some(&Before::new()), 1000, 1, ""), 5);
        let names: Vec<&str> = g.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["p30", "p29", "p28", "p27", "p26", "p5", "p4", "p3", "p2", "p1"]);
        assert_eq!(busiest(vec![], 5), vec![]);
    }

    #[test]
    fn gpu_load_is_the_busiest_engine() {
        let e = [
            ("pid_10_luid_0x0_0xD1_phys_0_eng_0_engtype_3D", 20.4),
            ("pid_11_luid_0x0_0xD1_phys_0_eng_0_engtype_3D", 15.0),
            ("pid_10_luid_0x0_0xD1_phys_0_eng_3_engtype_VideoDecode", 30.0),
            ("pid_12_luid_0x0_0xE7_phys_0_eng_0_engtype_3D", f64::NAN),
        ];
        assert_eq!(gpu_percent(e), Some(35));
        assert_eq!(gpu_percent([("x", 170.0)]), Some(100));
        assert_eq!(gpu_percent([]), None, "no GPU counters means unknown, not 0");
    }
}

//! Routines: a named list of steps ("open these apps, set the volume") that runs from the launcher, from Settings, or by
//! itself when something happens. A routine without a trigger is a workspace: one word opens everything for a task.
//!
//! What a routine can react to and do is a closed list, so a routine can never hold a command line or a script. This file
//! decides what a valid routine is and when it is due; the shell reads the PC's state and carries out the steps.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub const MAX_ROUTINES: usize = 50;
pub const MAX_STEPS: usize = 20;
const MAX_NAME: usize = 40;
const MAX_TEXT: usize = 80;
const MAX_LOG: usize = 40;
const MAX_TIMER_MINUTES: u32 = 24 * 60;
/// A set time that passed while the PC slept still counts for this long; later than that it is skipped.
const LATE_MINUTES: i64 = 10;
/// The same routine does not start by itself twice within this time, so two routines cannot keep setting each other off.
const COOLDOWN_MS: u64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Trigger {
    /// Minutes after midnight, local time.
    Time { minute: u32 },
    /// The file name of a program, e.g. `spotify.exe`.
    AppOpened { exe: String },
    AppClosed { exe: String },
    PluggedIn,
    Unplugged,
    BatteryBelow { percent: u8 },
    VexStarted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Step {
    /// An installed app, by the launcher's id. The name is only for showing.
    OpenApp { id: String, name: String },
    OpenPath { path: String },
    OpenLink { url: String },
    Timer { minutes: u32, label: String },
    Volume { percent: u8 },
    PauseMedia,
    PlayMedia,
    /// One line on the island.
    Message { text: String },
}

/// Hours in which a routine may start by itself, in minutes after midnight. `from > to` runs over midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hours {
    pub from: u32,
    pub to: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub trigger: Option<Trigger>,
    /// Monday first. All seven unless the user chose some.
    #[serde(default = "every_day")]
    pub days: [bool; 7],
    #[serde(default)]
    pub hours: Option<Hours>,
    pub steps: Vec<Step>,
}
fn yes() -> bool {
    true
}
fn every_day() -> [bool; 7] {
    [true; 7]
}

/// One time a routine ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub name: String,
    pub at_ms: u64,
    /// Started by its trigger rather than by the user.
    pub automatic: bool,
    pub done: usize,
    /// What did not work, in words. Empty when everything did.
    pub problems: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Book {
    pub routines: Vec<Routine>,
    /// Newest first.
    pub log: VecDeque<Run>,
}

fn line(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Only web addresses: no `file:`, no custom protocols that start programs.
fn web_link(url: &str) -> Option<String> {
    let u = url.trim();
    let rest = ["https://", "http://"].iter().find_map(|p| u.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| &u[p.len()..]))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    (!host.is_empty() && !host.contains('@') && u.len() <= 2000 && !u.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>'))).then(|| u.to_string())
}

/// A full path on a drive. Network shares are left out: opening one can send the user's sign-in to another computer.
fn local_path(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() > 3 && b.len() < 1000 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/') && !p.chars().any(char::is_control)
}

fn exe_name(s: &str) -> Option<String> {
    let e = s.trim().to_lowercase();
    (e.len() > 4 && e.len() <= 100 && e.ends_with(".exe") && !e.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])).then_some(e)
}

/// Tidy a routine from the page, or say what is wrong with it.
pub fn clean(mut r: Routine) -> Result<Routine, String> {
    r.name = line(&r.name, MAX_NAME);
    if r.name.is_empty() {
        return Err("Give the routine a name.".into());
    }
    if r.steps.is_empty() {
        return Err("Add at least one step.".into());
    }
    if r.steps.len() > MAX_STEPS {
        return Err(format!("A routine can have up to {MAX_STEPS} steps."));
    }
    match &mut r.trigger {
        Some(Trigger::Time { minute }) if *minute >= 1440 => return Err("Choose a time of day.".into()),
        Some(Trigger::AppOpened { exe } | Trigger::AppClosed { exe }) => *exe = exe_name(exe).ok_or("Enter the app's file name, such as spotify.exe.")?,
        Some(Trigger::BatteryBelow { percent }) if !(5..=95).contains(percent) => return Err("Choose a battery level from 5% to 95%.".into()),
        _ => {}
    }
    if r.trigger.is_some() && !r.days.contains(&true) {
        return Err("Choose at least one day.".into());
    }
    if let Some(h) = r.hours {
        if h.from >= 1440 || h.to >= 1440 || h.from == h.to {
            return Err("Choose two different times for the hours.".into());
        }
        // A set time has its own hour.
        if matches!(r.trigger, None | Some(Trigger::Time { .. })) {
            r.hours = None;
        }
    }
    for s in &mut r.steps {
        match s {
            Step::OpenApp { id, name } => {
                *name = line(name, MAX_TEXT);
                if id.is_empty() || id.len() > 1000 || name.is_empty() {
                    return Err("Choose an app to open.".into());
                }
            }
            Step::OpenPath { path } if !local_path(path) => return Err("Choose a file or folder on this PC.".into()),
            Step::OpenPath { .. } => {}
            Step::OpenLink { url } => *url = web_link(url).ok_or("A link must start with https:// or http://.")?,
            Step::Timer { minutes, label } => {
                *label = line(label, MAX_NAME);
                if *minutes == 0 || *minutes > MAX_TIMER_MINUTES {
                    return Err("A timer runs from 1 minute to 24 hours.".into());
                }
            }
            Step::Volume { percent } if *percent > 100 => return Err("Volume goes from 0 to 100%.".into()),
            Step::Message { text } => {
                *text = line(text, MAX_TEXT);
                if text.is_empty() {
                    return Err("Write the message to show.".into());
                }
            }
            Step::Volume { .. } | Step::PauseMedia | Step::PlayMedia => {}
        }
    }
    Ok(r)
}

impl Book {
    /// What is on disk may have been edited by hand: keep the routines that are valid.
    pub fn repaired(mut self) -> Self {
        let mut seen = HashSet::new();
        self.routines = self.routines.into_iter().filter_map(|r| clean(r).ok()).filter(|r| !r.id.is_empty() && seen.insert(r.id.clone())).take(MAX_ROUTINES).collect();
        self.log.truncate(MAX_LOG);
        self
    }

    /// Add a routine (empty id) or replace the one with its id. Returns the id.
    pub fn save(&mut self, r: Routine) -> Result<String, String> {
        let mut r = clean(r)?;
        if self.routines.iter().any(|o| o.id != r.id && o.name.to_lowercase() == r.name.to_lowercase()) {
            return Err(format!("There is already a routine called {}.", r.name));
        }
        if !r.id.is_empty() {
            let old = self.routines.iter_mut().find(|o| o.id == r.id).ok_or("That routine no longer exists.")?;
            *old = r.clone();
            return Ok(r.id);
        }
        if self.routines.len() >= MAX_ROUTINES {
            return Err(format!("You can have up to {MAX_ROUTINES} routines."));
        }
        let next = self.routines.iter().filter_map(|o| o.id.strip_prefix('r')?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
        r.id = format!("r{next}");
        self.routines.push(r.clone());
        Ok(r.id)
    }

    pub fn delete(&mut self, id: &str) {
        self.routines.retain(|r| r.id != id);
    }

    pub fn get(&self, id: &str) -> Option<&Routine> {
        self.routines.iter().find(|r| r.id == id)
    }

    pub fn record(&mut self, run: Run) {
        self.log.push_front(run);
        self.log.truncate(MAX_LOG);
    }
}

/// The PC as it is right now.
#[derive(Debug, Clone, Default)]
pub struct Now {
    /// For the cooldown; keeps counting whatever happens to the clock.
    pub uptime_ms: u64,
    /// Whole local days since some fixed day that was a Monday, and the minute of today.
    pub day: i64,
    pub minute: u32,
    /// Lower-case file names of what is running. None when nobody asked for it or it could not be read.
    pub running: Option<HashSet<String>>,
    pub plugged: Option<bool>,
    pub battery: Option<u8>,
}

/// Days since Monday 1 January 1900 for a calendar date.
pub fn day_number(year: i32, month: u32, day: u32) -> i64 {
    // Howard Hinnant's days-from-civil, moved from 1970 to 1900.
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468 + 25_567
}

/// What has to be watched for the enabled routines; nothing is read that no routine needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Needs {
    pub any: bool,
    pub apps: bool,
    pub power: bool,
}

pub fn needs(routines: &[Routine]) -> Needs {
    let mut n = Needs::default();
    for t in routines.iter().filter(|r| r.enabled).filter_map(|r| r.trigger.as_ref()) {
        n.any |= !matches!(t, Trigger::VexStarted);
        n.apps |= matches!(t, Trigger::AppOpened { .. } | Trigger::AppClosed { .. });
        n.power |= matches!(t, Trigger::PluggedIn | Trigger::Unplugged | Trigger::BatteryBelow { .. });
    }
    n
}

/// Remembers the last look at the PC, because every trigger is a change from one look to the next.
#[derive(Default)]
pub struct Watcher {
    last: Option<Now>,
    ran: HashMap<String, u64>,
    started: bool,
}

impl Watcher {
    /// The ids of the routines that are due now.
    pub fn due(&mut self, routines: &[Routine], now: Now) -> Vec<String> {
        let first = !std::mem::replace(&mut self.started, true);
        let mut out = Vec::new();
        for r in routines.iter().filter(|r| r.enabled) {
            let Some(t) = &r.trigger else { continue };
            let day = match t {
                Trigger::VexStarted => first.then_some(now.day),
                t => self.last.as_ref().and_then(|last| happened(t, last, &now)),
            };
            let Some(day) = day else { continue };
            let allowed = r.days[day.rem_euclid(7) as usize] && r.hours.is_none_or(|h| within(h, now.minute));
            let resting = self.ran.get(&r.id).is_some_and(|at| now.uptime_ms.saturating_sub(*at) < COOLDOWN_MS);
            if allowed && !resting {
                self.ran.insert(r.id.clone(), now.uptime_ms);
                out.push(r.id.clone());
            }
        }
        // A reading that failed does not erase the one before: the next change is still a change. One that nobody asks for
        // any more is dropped, or a routine switched on later would react to something that happened hours ago.
        let last = self.last.take();
        let need = needs(routines);
        let mut now = now;
        if let Some(l) = last {
            now.running = now.running.or(l.running.filter(|_| need.apps));
            now.plugged = now.plugged.or(l.plugged.filter(|_| need.power));
            now.battery = now.battery.or(l.battery.filter(|_| need.power));
        }
        self.last = Some(now);
        out
    }

    /// Forget what is running, for when no routine has been asking: the next look is a fresh start.
    pub fn forget(&mut self) {
        self.last = None;
    }
}

fn within(h: Hours, minute: u32) -> bool {
    if h.from < h.to {
        (h.from..h.to).contains(&minute)
    } else {
        minute >= h.from || minute < h.to
    }
}

/// The day a trigger happened on, if it happened between the two looks.
fn happened(t: &Trigger, last: &Now, now: &Now) -> Option<i64> {
    let had = |n: &Now, exe: &str| n.running.as_ref().map(|r| r.contains(exe));
    let yes = match t {
        Trigger::Time { minute } => {
            let at = |n: &Now| n.day * 1440 + i64::from(n.minute);
            // The latest moment it was due: today, or yesterday when today's is still to come.
            let today = now.day * 1440 + i64::from(*minute);
            let due = if today <= at(now) { today } else { today - 1440 };
            return (at(last) < due && at(now) - due <= LATE_MINUTES).then(|| due.div_euclid(1440));
        }
        Trigger::AppOpened { exe } => had(last, exe) == Some(false) && had(now, exe) == Some(true),
        Trigger::AppClosed { exe } => had(last, exe) == Some(true) && had(now, exe) == Some(false),
        Trigger::PluggedIn => last.plugged == Some(false) && now.plugged == Some(true),
        Trigger::Unplugged => last.plugged == Some(true) && now.plugged == Some(false),
        Trigger::BatteryBelow { percent } => now.plugged != Some(true) && last.battery.is_some_and(|b| b >= *percent) && now.battery.is_some_and(|b| b < *percent),
        Trigger::VexStarted => false,
    };
    yes.then_some(now.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routine(id: &str, trigger: Option<Trigger>) -> Routine {
        Routine { id: id.into(), name: format!("R {id}"), enabled: true, trigger, days: [true; 7], hours: None, steps: vec![Step::PauseMedia] }
    }
    fn at(day: i64, minute: u32) -> Now {
        Now { uptime_ms: (day as u64 * 1440 + u64::from(minute)) * 60_000, day, minute, ..Now::default() }
    }
    fn running(minute: u32, apps: &[&str]) -> Now {
        Now { running: Some(apps.iter().map(|s| s.to_string()).collect()), ..at(0, minute) }
    }
    fn power(minute: u32, plugged: bool, battery: u8) -> Now {
        Now { plugged: Some(plugged), battery: Some(battery), ..at(0, minute) }
    }

    #[test]
    fn a_set_time_runs_once_when_it_comes() {
        let r = [routine("a", Some(Trigger::Time { minute: 540 }))];
        let mut w = Watcher::default();
        assert!(w.due(&r, at(0, 540)).is_empty(), "VEX started in that very minute: not a change");
        let mut w = Watcher::default();
        let runs: Vec<u32> = (530..560).filter(|m| !w.due(&r, at(0, *m)).is_empty()).collect();
        assert_eq!(runs, [540]);
        assert_eq!(w.due(&r, at(1, 541)), ["a"], "and again the next day, even when that minute was missed");
    }

    #[test]
    fn a_time_slept_through_counts_only_for_a_little_while() {
        let r = [routine("a", Some(Trigger::Time { minute: 540 }))];
        let mut w = Watcher::default();
        w.due(&r, at(0, 500));
        assert_eq!(w.due(&r, at(0, 549)), ["a"]);
        let mut w = Watcher::default();
        w.due(&r, at(0, 500));
        assert!(w.due(&r, at(0, 700)).is_empty(), "hours late is no use to anyone");
    }

    #[test]
    fn a_time_just_before_midnight_belongs_to_its_own_day() {
        let mut only_monday = routine("a", Some(Trigger::Time { minute: 1439 }));
        only_monday.days = [true, false, false, false, false, false, false];
        let mut w = Watcher::default();
        w.due(std::slice::from_ref(&only_monday), at(0, 1430));
        assert_eq!(w.due(std::slice::from_ref(&only_monday), at(1, 2)), ["a"], "Monday 23:59, seen on Tuesday at 0:02");
        let mut w = Watcher::default();
        w.due(std::slice::from_ref(&only_monday), at(1, 1430));
        assert!(w.due(std::slice::from_ref(&only_monday), at(2, 2)).is_empty(), "not on Tuesday");
    }

    #[test]
    fn a_clock_set_back_does_not_run_it_twice_in_a_row() {
        let r = [routine("a", Some(Trigger::Time { minute: 150 }))];
        let mut w = Watcher::default();
        w.due(&r, at(0, 149));
        assert_eq!(w.due(&r, at(0, 150)).len(), 1);
        let back = Now { uptime_ms: at(0, 150).uptime_ms + 30_000, ..at(0, 149) };
        assert!(w.due(&r, back).is_empty());
        let again = Now { uptime_ms: at(0, 150).uptime_ms + 50_000, ..at(0, 150) };
        assert!(w.due(&r, again).is_empty());
    }

    #[test]
    fn apps_opening_and_closing() {
        let r = [routine("o", Some(Trigger::AppOpened { exe: "a.exe".into() })), routine("c", Some(Trigger::AppClosed { exe: "a.exe".into() }))];
        let mut w = Watcher::default();
        assert!(w.due(&r, running(0, &["a.exe"])).is_empty(), "already running when VEX looked first");
        assert_eq!(w.due(&r, running(1, &[])), ["c"]);
        assert!(w.due(&r, at(0, 2)).is_empty(), "an unreadable list is not an empty one");
        assert_eq!(w.due(&r, running(3, &["a.exe", "b.exe"])), ["o"]);
        assert!(w.due(&r, running(4, &["a.exe"])).is_empty());
    }

    #[test]
    fn switching_a_routine_on_again_starts_from_now() {
        let opened = routine("o", Some(Trigger::AppOpened { exe: "a.exe".into() }));
        let clock = routine("t", Some(Trigger::Time { minute: 900 }));
        let mut w = Watcher::default();
        w.due(&[opened.clone(), clock.clone()], running(0, &[]));
        w.due(std::slice::from_ref(&clock), at(0, 5));
        assert!(w.due(&[opened.clone(), clock.clone()], running(60, &["a.exe"])).is_empty(), "it opened while nobody was watching");
        w.due(&[opened.clone(), clock.clone()], running(61, &[]));
        assert_eq!(w.due(&[opened, clock], running(62, &["a.exe"])), ["o"]);
    }

    #[test]
    fn a_routine_rests_so_two_cannot_chase_each_other() {
        let r = [routine("o", Some(Trigger::AppOpened { exe: "a.exe".into() }))];
        let mut w = Watcher::default();
        let mut runs = 0;
        for i in 0..60u64 {
            let mut n = running(0, if i % 2 == 0 { &[] } else { &["a.exe"] });
            n.uptime_ms = i * 5_000;
            runs += w.due(&r, n).len();
        }
        assert!((4..=5).contains(&runs), "once a minute at most in five minutes, was {runs}");
    }

    #[test]
    fn power_changes_and_a_low_battery() {
        let r = [routine("in", Some(Trigger::PluggedIn)), routine("out", Some(Trigger::Unplugged)), routine("low", Some(Trigger::BatteryBelow { percent: 20 }))];
        let mut w = Watcher::default();
        assert!(w.due(&r, power(0, true, 19)).is_empty());
        assert_eq!(w.due(&r, power(1, false, 19)), ["out"], "already low: that is no change");
        assert_eq!(w.due(&r, power(5, true, 22)), ["in"]);
        assert_eq!(w.due(&r, power(9, false, 21)), ["out"]);
        assert_eq!(w.due(&r, power(12, false, 19)), ["low"]);
        assert!(w.due(&r, power(15, false, 18)).is_empty());
    }

    #[test]
    fn days_hours_and_the_switch_are_respected() {
        let mut r = routine("a", Some(Trigger::PluggedIn));
        r.hours = Some(Hours { from: 22 * 60, to: 6 * 60 });
        r.days[1] = false;
        let run = |r: &Routine, day: i64, minute: u32| {
            let mut w = Watcher::default();
            w.due(std::slice::from_ref(r), Now { plugged: Some(false), ..at(day, minute) });
            !w.due(std::slice::from_ref(r), Now { plugged: Some(true), ..at(day, minute) }).is_empty()
        };
        assert!(run(&r, 0, 23 * 60) && run(&r, 0, 5 * 60), "over midnight");
        assert!(!run(&r, 0, 12 * 60) && !run(&r, 0, 6 * 60));
        assert!(!run(&r, 1, 23 * 60) && !run(&r, 8, 23 * 60), "not on Tuesdays");
        r.enabled = false;
        assert!(!run(&r, 0, 23 * 60));
    }

    #[test]
    fn starting_vex_counts_once() {
        let r = [routine("s", Some(Trigger::VexStarted)), routine("w", None)];
        let mut w = Watcher::default();
        assert_eq!(w.due(&r, at(0, 5)), ["s"]);
        w.forget();
        assert!(w.due(&r, at(0, 50)).is_empty());
    }

    #[test]
    fn only_what_is_needed_is_watched() {
        assert_eq!(needs(&[routine("a", None), routine("b", Some(Trigger::VexStarted))]), Needs::default());
        assert_eq!(needs(&[routine("a", Some(Trigger::Time { minute: 1 }))]), Needs { any: true, apps: false, power: false });
        assert!(needs(&[routine("a", Some(Trigger::AppClosed { exe: "x.exe".into() }))]).apps);
        let off = Routine { enabled: false, ..routine("a", Some(Trigger::PluggedIn)) };
        assert_eq!(needs(&[off]), Needs::default());
    }

    #[test]
    fn weekdays_are_right() {
        assert_eq!(day_number(1900, 1, 1), 0);
        assert_eq!(day_number(2024, 2, 29) + 1, day_number(2024, 3, 1));
        for (y, m, d, weekday) in [(2026, 12, 21, 0), (2026, 12, 22, 1), (2000, 2, 29, 1), (1970, 1, 1, 3), (2027, 1, 3, 6)] {
            assert_eq!(day_number(y, m, d).rem_euclid(7), weekday, "{y}-{m}-{d}");
        }
    }

    #[test]
    fn steps_that_could_run_something_else_are_refused() {
        let with = |s: Step| clean(Routine { steps: vec![s], ..routine("", None) });
        for bad in ["file:///C:/x.exe", "javascript:alert(1)", "ms-settings:", "https://", "https://a.io/ b", "https://user@evil.io", "a.io", "https://a.io/\"&calc"] {
            assert!(with(Step::OpenLink { url: bad.into() }).is_err(), "{bad}");
        }
        assert!(with(Step::OpenLink { url: " HTTPS://a.io/x?y=1 ".into() }).is_ok());
        for bad in ["\\\\server\\share", "relative\\file", "C:", "/etc/passwd", "C:\\a\nb", "shell:startup"] {
            assert!(with(Step::OpenPath { path: bad.into() }).is_err(), "{bad}");
        }
        assert!(with(Step::OpenPath { path: "D:\\Work\\Plan.docx".into() }).is_ok());
        assert!(serde_json::from_str::<Step>(r#"{"type":"runCommand","command":"calc"}"#).is_err());
    }

    #[test]
    fn mistakes_are_explained() {
        let base = routine("", None);
        let why = |r: Routine| clean(r).unwrap_err();
        assert!(why(Routine { name: " \n".into(), ..base.clone() }).contains("name"));
        assert!(why(Routine { steps: vec![], ..base.clone() }).contains("step"));
        assert!(why(Routine { steps: vec![Step::PauseMedia; 21], ..base.clone() }).contains("up to"));
        assert!(why(Routine { trigger: Some(Trigger::Time { minute: 1440 }), ..base.clone() }).contains("time"));
        assert!(why(Routine { trigger: Some(Trigger::AppOpened { exe: "C:\\x.exe".into() }), ..base.clone() }).contains("file name"));
        assert!(why(Routine { trigger: Some(Trigger::PluggedIn), days: [false; 7], ..base.clone() }).contains("day"));
        assert!(why(Routine { steps: vec![Step::Timer { minutes: 0, label: String::new() }], ..base.clone() }).contains("minute"));
        let ok = clean(Routine { trigger: Some(Trigger::AppOpened { exe: " Spotify.EXE ".into() }), ..base }).unwrap();
        assert_eq!(ok.trigger, Some(Trigger::AppOpened { exe: "spotify.exe".into() }));
    }

    #[test]
    fn saving_replacing_and_repairing() {
        let mut b = Book::default();
        let id = b.save(Routine { name: "Study".into(), ..routine("", None) }).unwrap();
        assert!(b.save(Routine { name: "STUDY".into(), ..routine("", None) }).unwrap_err().contains("already"));
        b.save(Routine { name: "Study late".into(), ..routine(&id, None) }).unwrap();
        assert_eq!(b.routines.len(), 1);
        assert!(b.save(Routine { name: "x".into(), ..routine("r99", None) }).is_err(), "an unknown id is not a new routine");
        let second = b.save(Routine { name: "Two".into(), ..routine("", None) }).unwrap();
        assert_ne!(id, second);
        b.routines.push(Routine { steps: vec![], ..routine("bad", None) });
        b.routines.push(b.routines[0].clone());
        for i in 0..60 {
            b.record(Run { name: "x".into(), at_ms: i, automatic: false, done: 1, problems: vec![] });
        }
        assert_eq!((b.log.len(), b.log[0].at_ms), (MAX_LOG, 59));
        let json = serde_json::to_string(&b).unwrap();
        let back: Book = serde_json::from_str::<Book>(&json).unwrap().repaired();
        assert_eq!(back.routines.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Study late", "Two"]);
        b.delete(&id);
        assert!(b.get(&id).is_none());
    }
}

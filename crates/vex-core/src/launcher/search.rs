//! Turns what the user typed into the rows the launcher shows, and checks the rows it is asked to run.
//!
//! Nothing here touches the disk or starts anything: it works on the cached app list, the cached file
//! index and the launcher state that the shell passes in, so it is fast (called on every debounced
//! keystroke) and fully unit-testable.
//!
//! The UI never decides what a row *does*. When the user presses Enter it sends back the row's
//! `Target` together with the text that produced it, and `validate` re-derives the allowed targets from
//! that text. A forged or stale target (an app id that is not in the cache, a path that is not in the
//! index, a command that the text does not resolve to) is refused.

use serde::{Deserialize, Serialize};

use super::{
    catalog::{self, Control, Kind},
    commands::{self, Action, AiKind, Features},
    files::{self, FileEntry, FileKind},
    intent::{self, FileAsk, Intent},
    rank,
    store::LauncherState,
    AppEntry, AppKind,
};
use crate::settings::Launcher;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    App { id: String },
    File { path: String },
    Command { action: Action },
    /// One of the user's own routines.
    Routine { id: String },
    /// An entry of the clipboard history: copies it again.
    Clip { id: u64 },
}

/// What the launcher needs to know about a routine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineEntry {
    pub id: String,
    pub name: String,
    pub steps: usize,
}

/// One entry of the clipboard history, as the launcher shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipEntry {
    pub id: u64,
    pub text: String,
    pub image: bool,
}

type FindClips<'a> = &'a dyn Fn(&str) -> Vec<ClipEntry>;

/// What the user narrowed the search to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    #[default]
    All,
    Apps,
    Files,
    Settings,
    Clipboard,
    Actions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    App,
    File,
    Folder,
    Command,
    Web,
    Ai,
    /// A page of Windows Settings.
    Setting,
    Clip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Stable within one result list (used for React keys and selection).
    pub key: String,
    /// Group heading.
    pub section: &'static str,
    pub category: Category,
    pub title: String,
    pub subtitle: String,
    pub target: Target,
    /// False when the row cannot run; `reason` says why.
    pub available: bool,
    pub reason: Option<String>,
    pub pinned: bool,
    pub app_kind: Option<AppKind>,
    pub file_kind: Option<FileKind>,
}

pub struct Inputs<'a> {
    pub settings: &'a Launcher,
    pub state: &'a LauncherState,
    pub apps: &'a [AppEntry],
    /// False until the first app discovery has finished (so empty results are not "uninstalled").
    pub apps_ready: bool,
    pub files: &'a [FileEntry],
    pub routines: &'a [RoutineEntry],
    /// Documents opened lately, newest first (`modified` is when).
    pub recent_files: &'a [FileEntry],
    /// Widgets: (kind, title).
    pub widgets: &'a [(String, String)],
    /// Looks in the clipboard history; None when it is switched off.
    pub clips: Option<FindClips<'a>>,
}

impl Inputs<'_> {
    fn features(&self) -> Features {
        Features { web: self.settings.web, ai: self.settings.ai }
    }
}

fn app_subtitle(kind: AppKind) -> &'static str {
    match kind {
        AppKind::Desktop => "Application",
        AppKind::Store => "Microsoft Store app",
    }
}

fn app_row(section: &'static str, id: &str, name: &str, kind: AppKind, pinned: bool, installed: Option<bool>) -> Row {
    let missing = installed == Some(false);
    Row {
        key: format!("app:{id}"),
        section,
        category: Category::App,
        title: name.to_string(),
        subtitle: if missing { "No longer installed".into() } else { app_subtitle(kind).into() },
        target: Target::App { id: id.to_string() },
        available: !missing,
        reason: missing.then(|| "This app is no longer installed. Remove it from the list.".to_string()),
        pinned,
        app_kind: Some(kind),
        file_kind: None,
    }
}

fn routine_row(r: &RoutineEntry) -> Row {
    Row {
        key: format!("routine:{}", r.id),
        section: "Routines",
        category: Category::Command,
        title: r.name.clone(),
        subtitle: format!("Routine, {} step{}", r.steps, if r.steps == 1 { "" } else { "s" }),
        target: Target::Routine { id: r.id.clone() },
        available: true,
        reason: None,
        pinned: false,
        app_kind: None,
        file_kind: None,
    }
}

fn file_row(e: &FileEntry) -> Row {
    let folder = e.kind == FileKind::Folder;
    Row {
        key: format!("file:{}", e.path),
        section: if folder { "Folders" } else { "Files" },
        category: if folder { Category::Folder } else { Category::File },
        title: e.name.clone(),
        subtitle: files::parent_of(&e.path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        target: Target::File { path: e.path.clone() },
        available: true,
        reason: None,
        pinned: false,
        app_kind: None,
        file_kind: Some(e.kind),
    }
}

fn command_row(i: usize, m: commands::CommandMatch) -> Row {
    let category = match m.action {
        Action::WebSearch { .. } | Action::SiteSearch { .. } => Category::Web,
        Action::Ai { .. } => Category::Ai,
        _ => Category::Command,
    };
    let section = match category {
        Category::Web => "Web",
        Category::Ai => "AI",
        _ => "Commands",
    };
    Row {
        key: format!("cmd:{i}:{}", m.id),
        section,
        category,
        title: m.title,
        subtitle: m.subtitle,
        target: Target::Command { action: m.action },
        available: m.available,
        reason: m.reason,
        pinned: false,
        app_kind: None,
        file_kind: None,
    }
}

fn web_fallback(query: &str) -> Row {
    Row {
        key: "web:fallback".into(),
        section: "Web",
        category: Category::Web,
        title: format!("Search the web for \u{201c}{query}\u{201d}"),
        subtitle: "Opens your default browser".into(),
        target: Target::Command { action: Action::WebSearch { query: query.to_string() } },
        available: true,
        reason: None,
        pinned: false,
        app_kind: None,
        file_kind: None,
    }
}

fn ai_fallback(query: &str) -> Row {
    Row {
        key: "ai:fallback".into(),
        section: "AI",
        category: Category::Ai,
        title: "Ask AI".into(),
        subtitle: query.to_string(),
        target: Target::Command { action: Action::Ai { kind: AiKind::Ask, text: query.to_string(), language: None } },
        available: true,
        reason: None,
        pinned: false,
        app_kind: None,
        file_kind: None,
    }
}

fn clean(q: &str) -> String {
    q.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string()
}

fn control_row(e: catalog::Entry) -> Row {
    let (section, category) = match e.kind {
        Kind::Vex => ("VEX", Category::Command),
        Kind::System => ("System", Category::Command),
        Kind::Windows => ("Windows settings", Category::Setting),
    };
    simple(section, category, format!("do:{}", e.title), e.title, e.subtitle, Target::Command { action: Action::Control { what: e.control } })
}

fn simple(section: &'static str, category: Category, key: String, title: String, subtitle: String, target: Target) -> Row {
    Row { key, section, category, title, subtitle, target, available: true, reason: None, pinned: false, app_kind: None, file_kind: None }
}

fn clip_row(c: ClipEntry) -> Row {
    let title = c.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    simple("Clipboard", Category::Clip, format!("clip:{}", c.id), title, if c.image { "Copied image".into() } else { "Copied text".into() }, Target::Clip { id: c.id })
}

fn recent_row(e: &FileEntry) -> Row {
    Row { section: "Recent files", key: format!("recent:{}", e.path), ..file_row(e) }
}

/// Rows before anything is typed: what the user is likely to want, within the chosen filter.
fn start_rows(filter: Filter, i: &Inputs) -> Vec<Row> {
    let installed = |id: &str| i.apps_ready.then(|| i.apps.iter().any(|a| a.id == id));
    let s = i.settings;
    let mut rows: Vec<Row> = Vec::new();
    match filter {
        Filter::All => {
            if s.apps {
                rows.extend(i.state.pins.iter().map(|p| app_row("Pinned", &p.id, &p.name, p.kind, true, installed(&p.id))));
            }
            if s.remember_recents {
                if s.apps {
                    rows.extend(i.state.recents.iter().filter(|r| !i.state.is_pinned(&r.id)).take(5).map(|r| app_row("Recent", &r.id, &r.name, r.kind, false, installed(&r.id))));
                }
                if s.files {
                    rows.extend(i.recent_files.iter().take(3).map(recent_row));
                }
                rows.extend(i.state.history.iter().take(3).map(|h| {
                    simple("Recent searches", Category::Command, format!("again:{h}"), h.clone(), "Search again".into(), Target::Command { action: Action::Fill { text: h.clone() } })
                }));
            }
        }
        Filter::Apps if s.apps => {
            let mut apps: Vec<&AppEntry> = i.apps.iter().collect();
            apps.sort_by_key(|a| (std::cmp::Reverse(i.state.habit(&format!("app:{}", a.id))), a.name.to_lowercase()));
            rows.extend(apps.into_iter().take(BROWSE).map(|a| app_row("Applications", &a.id, &a.name, a.kind, i.state.is_pinned(&a.id), None)));
        }
        Filter::Files if s.files => {
            rows.extend(i.recent_files.iter().take(8).map(recent_row));
            rows.extend(files::pick(i.files, "", None, &[], true, 20).into_iter().filter(|f| f.kind != FileKind::Folder && !i.recent_files.iter().take(8).any(|r| r.path == f.path)).map(|f| Row { section: "Changed lately", ..file_row(f) }));
        }
        Filter::Settings => rows.extend(controls(i).filter(is_page).map(control_row)),
        Filter::Actions => {
            rows.extend(i.routines.iter().map(routine_row));
            rows.extend(controls(i).filter(|e| !is_page(e)).map(control_row));
        }
        Filter::Clipboard => rows.extend(clip_rows("", BROWSE, i)),
        _ => {}
    }
    rows
}

/// How many rows a filter shows before anything is typed.
const BROWSE: usize = 50;

fn is_page(e: &catalog::Entry) -> bool {
    matches!(e.control, Control::WindowsPage { .. } | Control::VexPage { .. })
}

/// The controls the user has switched on.
fn controls<'a>(i: &'a Inputs) -> impl Iterator<Item = catalog::Entry> + 'a {
    catalog::entries(i.widgets).into_iter().filter(|e| if e.kind == Kind::Windows { i.settings.windows_settings } else { i.settings.commands })
}

fn clip_rows(text: &str, limit: usize, i: &Inputs) -> Vec<Row> {
    if !i.settings.clipboard {
        return Vec::new();
    }
    match i.clips {
        Some(find) => find(text).into_iter().take(limit).map(clip_row).collect(),
        None => vec![simple(
            "Clipboard",
            Category::Command,
            "clips:off".into(),
            "Clipboard history is off".into(),
            "Open its settings to turn it on".into(),
            Target::Command { action: Action::Control { what: Control::VexPage { page: "clipboard".into() } } },
        )],
    }
}

/// The commands the text stands for, whether typed as one ("timer 25") or said ("start a 25-minute timer").
fn commands_for(q: &str, i: &Inputs) -> Vec<commands::CommandMatch> {
    let s = i.settings;
    let intent = intent::parse(q);
    let mut found = match &intent {
        Some(Intent::Command(text)) => commands::resolve(text, i.features()),
        // "open chrome": only the places the command knows; everything else is looked for by name.
        Some(Intent::Open(text)) => commands::resolve(&format!("open {text}"), i.features()).into_iter().filter(|m| m.available).collect(),
        Some(Intent::Files(_) | Intent::Clips(_)) => Vec::new(),
        None => commands::resolve(q, i.features()),
    };
    if let Some(percent) = catalog::volume(q) {
        found = vec![commands::CommandMatch { id: "volume".into(), title: format!("Set the volume to {percent}%"), subtitle: "This PC's sound".into(), action: Action::Control { what: Control::Volume { percent } }, available: true, reason: None }];
    }
    found.retain(|m| match m.action {
        Action::WebSearch { .. } | Action::SiteSearch { .. } => s.web,
        Action::Ai { .. } => s.ai,
        _ => s.commands,
    });
    found
}

/// Everything on this PC whose name fits, each with how well.
fn local(q: &str, filter: Filter, i: &Inputs, max: usize) -> Vec<(u32, Row)> {
    let s = i.settings;
    let on = |f: Filter| filter == Filter::All || filter == f;
    // Alone, a kind of result may fill the list; together, each leaves room for the others.
    let share = |n: usize| if filter == Filter::All { n.min(max) } else { BROWSE };
    let habit = |key: &str| if s.remember_recents { i.state.habit(key) } else { 0 };
    let mut out: Vec<(u32, Row)> = Vec::new();

    if s.apps && on(Filter::Apps) {
        let boost = |a: &AppEntry| -> u32 {
            let pin = if i.state.is_pinned(&a.id) { 150 } else { 0 };
            let recent = if s.remember_recents { i.state.recents.iter().position(|r| r.id == a.id).map_or(0, |p| 100u32.saturating_sub(p as u32 * 5)) } else { 0 };
            pin + recent.max(habit(&format!("app:{}", a.id)))
        };
        out.extend(rank::rank(i.apps, q, |a| a.name.as_str(), boost, share(max)).into_iter().map(|r| (r.score + 60, app_row("Applications", &r.item.id, &r.item.name, r.item.kind, i.state.is_pinned(&r.item.id), None))));
    }
    if on(Filter::Actions) {
        out.extend(rank::rank(i.routines, q, |r| r.name.as_str(), |r| habit(&format!("routine:{}", r.id)), share(3)).into_iter().map(|r| (r.score + 50, routine_row(&r.item))));
    }
    if on(Filter::Settings) || on(Filter::Actions) {
        let mut found: Vec<(u32, Row)> = controls(i)
            .filter(|e| filter == Filter::All || is_page(e) == (filter == Filter::Settings))
            .filter_map(|e| catalog::score(q, &e).map(|n| (n, control_row(e))))
            .map(|(n, r)| (n + habit(&r.key), r))
            .collect();
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        // VEX's own pages are many and alike; a weak match on all of them would bury the rest.
        let mut each = std::collections::HashMap::<&str, usize>::new();
        found.retain(|(_, r)| {
            let n = each.entry(r.section).or_default();
            *n += 1;
            *n <= share(3)
        });
        out.extend(found);
    }
    let long_enough = q.chars().count() >= 2;
    if s.files && on(Filter::Files) && long_enough {
        let mut found: Vec<(u32, &FileEntry)> = i.recent_files.iter().filter_map(|f| rank::score(q, &f.name).map(|n| (n + 40, f))).collect();
        for (n, f) in files::ranked(i.files, q, None, &[], share((max / 2).max(3))) {
            if !found.iter().any(|(_, r)| r.path == f.path) {
                found.push((n, f));
            }
        }
        out.extend(found.into_iter().map(|(n, f)| (n + habit(&format!("file:{}", f.path)), file_row(f))));
    }
    if on(Filter::Clipboard) && i.clips.is_some() && (q.chars().count() >= 3 || filter == Filter::Clipboard) {
        out.extend(clip_rows(q, share(3), i).into_iter().map(|r| (300, r)));
    }
    out
}

/// Keep the best `max`, then put them in groups, the group with the best match first.
fn grouped(mut found: Vec<(u32, Row)>, max: usize) -> Vec<Row> {
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    found.truncate(max);
    let mut order: Vec<&'static str> = Vec::new();
    for (_, r) in &found {
        if !order.contains(&r.section) {
            order.push(r.section);
        }
    }
    let place = |r: &Row| order.iter().position(|s| *s == r.section);
    let mut rows: Vec<Row> = found.into_iter().map(|(_, r)| r).collect();
    rows.sort_by_key(place);
    rows
}

fn asked_files(ask: &FileAsk, limit: usize, i: &Inputs) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    if ask.recent {
        let fits = |f: &&FileEntry| files::fits(f, ask.kind, ask.ext) && (ask.text.is_empty() || rank::score(&ask.text, &f.name).is_some());
        rows.extend(i.recent_files.iter().filter(fits).take(limit).map(recent_row));
    }
    for f in files::pick(i.files, &ask.text, ask.kind, ask.ext, ask.recent, limit) {
        if !rows.iter().any(|r| r.target == Target::File { path: f.path.clone() }) {
            rows.push(file_row(f));
        }
    }
    rows.truncate(limit);
    rows
}

/// Results for the typed text. `query` is used as typed (trimmed).
pub fn search(query: &str, filter: Filter, i: &Inputs) -> Vec<Row> {
    let q = clean(query);
    let max = i.settings.max_results.clamp(3, 12) as usize;
    if q.is_empty() {
        return start_rows(filter, i);
    }
    let limit = if filter == Filter::All { max } else { BROWSE };
    let intent = intent::parse(&q);
    let on = |f: Filter| filter == Filter::All || filter == f;

    let mut main = match &intent {
        Some(Intent::Files(ask)) if i.settings.files && on(Filter::Files) => asked_files(ask, limit, i),
        Some(Intent::Clips(text)) if on(Filter::Clipboard) => clip_rows(text, limit, i),
        _ => {
            let commands: Vec<Row> = commands_for(&q, i).into_iter().enumerate().map(|(n, m)| command_row(n, m)).filter(|r| r.category == Category::Command && on(Filter::Actions)).collect();
            // A typed command word (or a calculation) is what the user is after: show it first.
            // A bare command word ("note") still lets the app of that name come first.
            let first = q.chars().next().unwrap_or(' ');
            let commands_first = q.contains(char::is_whitespace) || first == '=' || first.is_ascii_digit() || matches!(first, '(' | '-' | '.' | '+');
            let name = match &intent {
                Some(Intent::Open(text)) => text.as_str(),
                _ => q.as_str(),
            };
            let rows = local(name, filter, i, max);
            // Between the good matches and the guesses, when it does not come first.
            let at = if commands_first { 5000 } else { 450 };
            grouped(commands.into_iter().enumerate().map(|(n, r)| (at - n as u32, r)).chain(rows).collect(), limit)
        }
    };
    if filter == Filter::All {
        main.extend(tail(&q, &intent, i));
    }
    main
}

/// The web and AI rows: from a command word ("search x", "ask x"), or as the last thing to try.
fn tail(q: &str, intent: &Option<Intent>, i: &Inputs) -> Vec<Row> {
    let mut out: Vec<Row> = commands_for(q, i).into_iter().enumerate().map(|(n, m)| command_row(100 + n, m)).filter(|r| matches!(r.category, Category::Web | Category::Ai)).collect();
    if intent.is_some() {
        // A sentence that was understood is not a web search.
        return out;
    }
    if i.settings.web && !out.iter().any(|r| r.category == Category::Web) {
        out.push(web_fallback(q));
    }
    if i.settings.ai && !out.iter().any(|r| r.category == Category::Ai) && (q.ends_with('?') || q.split_whitespace().count() >= 3) {
        out.push(ai_fallback(q));
    }
    out
}

/// The name under which a run is counted. It is the row's key, so that what is used often can be ranked higher.
pub fn use_key(t: &Target, widgets: &[(String, String)]) -> Option<String> {
    match t {
        Target::App { id } => Some(format!("app:{id}")),
        Target::File { path } => Some(format!("file:{path}")),
        Target::Routine { id } => Some(format!("routine:{id}")),
        Target::Command { action: Action::Control { what } } => catalog::entries(widgets).into_iter().find(|e| e.control == *what).map(|e| format!("do:{}", e.title)),
        _ => None,
    }
}

/// Whether this is one of the listed controls. They hold no typed text, so it does not matter what was typed.
fn known_control(c: &Control, i: &Inputs) -> bool {
    match c {
        Control::Volume { percent } => *percent <= 100 && i.settings.commands,
        c => controls(i).any(|e| e.control == *c),
    }
}

/// Whether `target` is something the text `input` is allowed to run. The shell calls this before it
/// acts on anything the UI sent.
pub fn validate(input: &str, target: &Target, i: &Inputs) -> Result<(), String> {
    match target {
        Target::App { id } => {
            if !i.settings.apps {
                return Err("Application search is switched off.".into());
            }
            if i.apps.iter().any(|a| &a.id == id) || i.state.pins.iter().any(|p| &p.id == id) || i.state.recents.iter().any(|r| &r.id == id) {
                Ok(())
            } else {
                Err("That app is not in the launcher's list.".into())
            }
        }
        Target::File { path } => {
            if !i.settings.files {
                return Err("File search is switched off.".into());
            }
            if i.files.iter().chain(i.recent_files).any(|f| &f.path == path) {
                Ok(())
            } else {
                Err("That file is not in the launcher's index.".into())
            }
        }
        Target::Routine { id } => {
            if i.routines.iter().any(|r| &r.id == id) {
                Ok(())
            } else {
                Err("That routine no longer exists.".into())
            }
        }
        Target::Clip { id } => {
            if i.settings.clipboard && i.clips.is_some_and(|find| find("").iter().any(|c| c.id == *id)) {
                Ok(())
            } else {
                Err("That is no longer in the clipboard history.".into())
            }
        }
        Target::Command { action: Action::Control { what } } => known_control(what, i).then_some(()).ok_or_else(|| "That is switched off or does not exist.".into()),
        Target::Command { action } => {
            let q = clean(input);
            match action {
                Action::WebSearch { query } => {
                    if !i.settings.web {
                        return Err("Web search is switched off.".into());
                    }
                    let typed_ok = clean(query) == q || commands_for(&q, i).iter().any(|m| m.action == *action);
                    if typed_ok && !clean(query).is_empty() {
                        Ok(())
                    } else {
                        Err("The search text does not match what was typed.".into())
                    }
                }
                Action::Ai { kind, text, .. } => {
                    if !i.settings.ai {
                        return Err("AI commands are switched off.".into());
                    }
                    let resolved = commands_for(&q, i).iter().any(|m| m.action == *action);
                    let fallback = *kind == AiKind::Ask && clean(text) == q;
                    if resolved || fallback {
                        Ok(())
                    } else {
                        Err("The AI request does not match what was typed.".into())
                    }
                }
                Action::Fill { .. } | Action::Invalid => Err("That entry cannot be run.".into()),
                other => {
                    if !i.settings.commands {
                        return Err("Quick commands are switched off.".into());
                    }
                    if commands_for(&q, i).iter().any(|m| m.available && m.action == *other) {
                        Ok(())
                    } else {
                        Err("That command does not match what was typed.".into())
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::store::Remembered;

    fn app(id: &str, name: &str) -> AppEntry {
        AppEntry { id: id.into(), name: name.into(), kind: AppKind::Desktop }
    }

    fn file(name: &str, kind: FileKind) -> FileEntry {
        FileEntry { path: format!("C:\\Users\\me\\Documents\\{name}"), name: name.into(), kind, modified: 1 }
    }

    fn clips(q: &str) -> Vec<ClipEntry> {
        [(1, "Invoice 2041 is due"), (2, "https://example.com/a")].into_iter().filter(|c| c.1.to_lowercase().contains(q)).map(|(id, t)| ClipEntry { id, text: t.into(), image: false }).collect()
    }

    struct Fixture {
        settings: Launcher,
        state: LauncherState,
        apps: Vec<AppEntry>,
        files: Vec<FileEntry>,
        routines: Vec<RoutineEntry>,
        recent: Vec<FileEntry>,
        widgets: Vec<(String, String)>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                settings: Launcher::default(),
                state: LauncherState::default(),
                apps: vec![app("a1", "Visual Studio Code"), app("a2", "Notepad"), app("a3", "Calculator"), app("a4", "Chrome")],
                files: vec![file("budget.xlsx", FileKind::Document), file("Projects", FileKind::Folder), file("holiday.png", FileKind::Image)],
                routines: vec![RoutineEntry { id: "r1".into(), name: "Study".into(), steps: 3 }],
                recent: Vec::new(),
                widgets: vec![("countdown".into(), "Countdown".into())],
            }
        }

        fn inputs(&self) -> Inputs<'_> {
            Inputs { settings: &self.settings, state: &self.state, apps: &self.apps, apps_ready: true, files: &self.files, routines: &self.routines, recent_files: &self.recent, widgets: &self.widgets, clips: Some(&clips) }
        }

        fn run(&self, q: &str) -> Vec<Row> {
            search(q, Filter::All, &self.inputs())
        }
    }

    #[test]
    fn a_routine_is_found_by_name_and_only_a_real_one_runs() {
        let f = Fixture::new();
        let rows = f.run("stu");
        assert_eq!((rows[0].section, rows[0].title.as_str(), rows[0].subtitle.as_str()), ("Routines", "Study", "Routine, 3 steps"));
        assert!(validate("stu", &rows[0].target, &f.inputs()).is_ok());
        assert!(validate("stu", &Target::Routine { id: "r9".into() }, &f.inputs()).is_err());
        assert!(f.run("chrome").iter().all(|r| r.section != "Routines"));
    }

    #[test]
    fn empty_query_shows_pins_then_recents() {
        let mut f = Fixture::new();
        f.state.pin(Remembered { id: "a2".into(), name: "Notepad".into(), kind: AppKind::Desktop });
        f.state.record_launch(Remembered { id: "a4".into(), name: "Chrome".into(), kind: AppKind::Desktop }, 10);
        let rows = f.run("");
        assert_eq!(rows[0].section, "Pinned");
        assert!(rows[0].pinned);
        assert_eq!(rows[1].section, "Recent");
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn recents_respect_the_setting() {
        let mut f = Fixture::new();
        f.state.record_launch(Remembered { id: "a4".into(), name: "Chrome".into(), kind: AppKind::Desktop }, 10);
        f.settings.remember_recents = false;
        assert!(f.run("").is_empty());
    }

    #[test]
    fn uninstalled_pin_is_marked_unavailable() {
        let mut f = Fixture::new();
        f.state.pin(Remembered { id: "gone".into(), name: "Old Tool".into(), kind: AppKind::Desktop });
        let rows = f.run("");
        assert!(!rows[0].available);
        assert_eq!(rows[0].subtitle, "No longer installed");
        // before the first discovery finishes nothing is declared missing
        let mut inp = f.inputs();
        inp.apps_ready = false;
        assert!(search("", Filter::All, &inp)[0].available);
    }

    #[test]
    fn typing_finds_apps_and_files() {
        let f = Fixture::new();
        let rows = f.run("note");
        assert_eq!(rows[0].title, "Notepad");
        let rows = f.run("budget");
        assert!(rows.iter().any(|r| r.category == Category::File && r.title == "budget.xlsx"));
        let rows = f.run("proj");
        assert!(rows.iter().any(|r| r.category == Category::Folder && r.section == "Folders"));
    }

    #[test]
    fn pins_and_recents_boost_ranking() {
        let mut f = Fixture::new();
        f.apps.push(app("a5", "Calendar Pro Edition"));
        let plain = f.run("cal");
        assert_eq!(plain[0].title, "Calculator"); // shorter name wins at equal match
        f.state.pin(Remembered { id: "a5".into(), name: "Calendar Pro Edition".into(), kind: AppKind::Desktop });
        assert_eq!(f.run("cal")[0].title, "Calendar Pro Edition");
    }

    #[test]
    fn calculator_comes_first() {
        let f = Fixture::new();
        let rows = f.run("calc 245 * 18");
        assert_eq!(rows[0].category, Category::Command);
        assert_eq!(rows[0].title, "4410");
        let rows = f.run("2+2");
        assert_eq!(rows[0].title, "4");
    }

    #[test]
    fn category_switches_are_honoured() {
        let mut f = Fixture::new();
        f.settings.apps = false;
        assert!(f.run("note").iter().all(|r| r.category != Category::App));
        f.settings.files = false;
        assert!(f.run("budget").iter().all(|r| r.category != Category::File));
        f.settings.commands = false;
        assert!(f.run("calc 1+1").iter().all(|r| r.category != Category::Command));
        f.settings.web = false;
        assert!(f.run("zzz").iter().all(|r| r.category != Category::Web));
        f.settings.ai = false;
        assert!(f.run("what is a firewall?").iter().all(|r| r.category != Category::Ai));
    }

    #[test]
    fn web_row_is_a_fallback_and_never_adds_local_content() {
        let f = Fixture::new();
        let rows = f.run("cybersecurity");
        let web: Vec<_> = rows.iter().filter(|r| r.category == Category::Web).collect();
        assert_eq!(web.len(), 1);
        assert_eq!(web[0].target, Target::Command { action: Action::WebSearch { query: "cybersecurity".into() } });
        // explicit command: no duplicate fallback
        let rows = f.run("search cybersecurity");
        assert_eq!(rows.iter().filter(|r| r.category == Category::Web).count(), 1);
    }

    #[test]
    fn ai_row_only_for_question_like_text() {
        let f = Fixture::new();
        assert!(f.run("notepad").iter().all(|r| r.category != Category::Ai));
        assert!(f.run("what is a firewall").iter().any(|r| r.category == Category::Ai));
        assert!(f.run("firewall?").iter().any(|r| r.category == Category::Ai));
        assert!(f.run("explain how tcp works").iter().any(|r| r.category == Category::Ai));
    }

    #[test]
    fn results_respect_the_maximum() {
        let mut f = Fixture::new();
        f.apps = (0..40).map(|n| app(&format!("x{n}"), &format!("Tool {n}"))).collect();
        f.settings.max_results = 5;
        let rows = f.run("tool");
        let main = rows.iter().filter(|r| r.category == Category::App).count();
        assert_eq!(main, 5);
    }

    #[test]
    fn unavailable_commands_say_why() {
        let f = Fixture::new();
        let rows = f.run("timer sometime");
        let t = rows.iter().find(|r| r.title.to_lowercase().contains("timer")).unwrap();
        assert!(!t.available);
        assert!(t.reason.is_some());
        assert!(f.run("timer 10 minutes")[0].available);
    }

    #[test]
    fn validation_accepts_real_rows_and_refuses_forged_ones() {
        let f = Fixture::new();
        let inp = f.inputs();
        for q in ["note", "calc 6*7", "budget", "cybersecurity", "what is a firewall?"] {
            for row in f.run(q) {
                if row.available {
                    assert!(validate(q, &row.target, &inp).is_ok(), "{q}: {:?}", row.target);
                }
            }
        }
        assert!(validate("x", &Target::App { id: "evil.exe".into() }, &inp).is_err());
        assert!(validate("x", &Target::File { path: "C:\\Windows\\System32\\cmd.exe".into() }, &inp).is_err());
        // a command that the text does not produce
        assert!(validate("hello", &Target::Command { action: Action::OpenWindowsSettings }, &inp).is_err());
        assert!(validate("hello", &Target::Command { action: Action::Invalid }, &inp).is_err());
        // web search text must be what was typed
        assert!(validate("hello", &Target::Command { action: Action::WebSearch { query: "my secret".into() } }, &inp).is_err());
        assert!(validate("hello", &Target::Command { action: Action::WebSearch { query: "hello".into() } }, &inp).is_ok());
        // AI text must be what was typed
        assert!(validate("hello there you", &Target::Command { action: Action::Ai { kind: AiKind::Ask, text: "clipboard contents".into(), language: None } }, &inp).is_err());
    }

    #[test]
    fn switched_off_categories_refuse_to_run() {
        let mut f = Fixture::new();
        f.settings.web = false;
        let q = "hello";
        let t = Target::Command { action: Action::WebSearch { query: q.into() } };
        assert!(validate(q, &t, &f.inputs()).is_err());
    }

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn the_sentences_from_the_brief_work() {
        let mut f = Fixture::new();
        f.files.extend([FileEntry { modified: 50, ..file("old.pdf", FileKind::Document) }, FileEntry { modified: 90, ..file("new.pdf", FileKind::Document) }]);
        let top = |q: &str| f.run(q).into_iter().next().unwrap_or_else(|| panic!("nothing for {q}"));
        assert_eq!(top("Start a 25-minute timer.").target, Target::Command { action: Action::Timer { seconds: 1500, label: String::new() } });
        assert_eq!(top("Open Chrome.").target, Target::App { id: "a4".into() });
        assert_eq!(titles(&f.run("Search for my recent PDFs.")), ["new.pdf", "old.pdf"]);
        assert_eq!(top("Take a screenshot.").target, Target::Command { action: Action::Control { what: Control::Screenshot { mode: catalog::Shot::Region } } });
        assert_eq!(top("Switch to dark mode.").target, Target::Command { action: Action::Control { what: Control::Theme { theme: catalog::Look::Dark } } });
        assert_eq!(top("Find my copied text.").target, Target::Clip { id: 1 });
        for q in ["Start a 25-minute timer.", "Open Chrome.", "Search for my recent PDFs.", "Take a screenshot.", "Switch to dark mode.", "Find my copied text."] {
            for r in f.run(q) {
                assert!(validate(q, &r.target, &f.inputs()).is_ok(), "{q}: {:?}", r.target);
            }
        }
    }

    #[test]
    fn every_kind_is_found_and_the_best_group_comes_first() {
        let f = Fixture::new();
        let rows = f.run("wifi");
        assert_eq!((rows[0].section, rows[0].title.as_str()), ("Windows settings", "Wi-Fi"));
        assert_eq!(f.run("invoice")[0].section, "Clipboard");
        assert_eq!(f.run("chorme")[0].title, "Chrome", "a slip of the finger");
        assert_eq!(f.run("volume 30")[0].title, "Set the volume to 30%");
        assert!(f.run("countdown").iter().any(|r| r.title == "Countdown widget"));
        // each group stays together
        let sections: Vec<_> = f.run("c").iter().map(|r| r.section).collect();
        let mut runs = sections.clone();
        runs.dedup();
        let unique: std::collections::HashSet<_> = sections.iter().collect();
        assert_eq!(runs.len(), unique.len(), "{sections:?}");
    }

    #[test]
    fn a_filter_shows_only_its_kind_and_can_be_browsed() {
        let mut f = Fixture::new();
        f.recent = vec![file("plan.docx", FileKind::Document)];
        let all = |filter, q: &str| search(q, filter, &f.inputs());
        assert!(all(Filter::Apps, "").len() == 4 && all(Filter::Apps, "note").iter().all(|r| r.category == Category::App));
        assert_eq!(all(Filter::Files, "")[0].title, "plan.docx");
        assert!(all(Filter::Settings, "").iter().any(|r| r.title == "Bluetooth and devices"));
        assert!(all(Filter::Settings, "sound").iter().all(|r| r.section == "Windows settings" || r.title.starts_with("VEX settings")));
        assert!(all(Filter::Actions, "").iter().any(|r| r.title == "Study"));
        assert_eq!(all(Filter::Clipboard, "").len(), 2);
        assert_eq!(all(Filter::Clipboard, "in")[0].title, "Invoice 2041 is due");
        for filter in [Filter::Apps, Filter::Files, Filter::Settings, Filter::Clipboard, Filter::Actions] {
            for r in all(filter, "") {
                assert!(validate("", &r.target, &f.inputs()).is_ok(), "{:?}", r.target);
            }
            assert!(all(filter, "zzqqzz").iter().all(|r| r.category != Category::Web), "{filter:?}");
        }
    }

    #[test]
    fn clipboard_history_that_is_off_says_so_only_when_asked() {
        let f = Fixture::new();
        let mut i = f.inputs();
        i.clips = None;
        let rows = search("find my copied text", Filter::All, &i);
        assert_eq!(rows[0].title, "Clipboard history is off");
        assert!(validate("x", &rows[0].target, &i).is_ok());
        assert!(search("invoice", Filter::All, &i).iter().all(|r| r.section != "Clipboard"));
        assert!(validate("x", &Target::Clip { id: 1 }, &i).is_err());
    }

    #[test]
    fn what_is_used_often_moves_up_and_switched_off_sources_stay_out() {
        let mut f = Fixture::new();
        f.apps = vec![app("a", "Paint"), app("b", "Paint Studio")];
        assert_eq!(f.run("pai")[0].title, "Paint");
        for _ in 0..6 {
            f.state.record_use("app:b");
        }
        assert_eq!(f.run("pai")[0].title, "Paint Studio");
        f.settings.windows_settings = false;
        assert!(f.run("wifi").iter().all(|r| r.category != Category::Setting));
        f.settings.commands = false;
        assert!(f.run("dark mode").iter().all(|r| r.section != "VEX"));
        let dark = Target::Command { action: Action::Control { what: Control::Lock } };
        assert!(validate("lock", &dark, &f.inputs()).is_err());
    }

    #[test]
    fn a_run_is_counted_under_the_rows_own_key() {
        let f = Fixture::new();
        for (q, n) in [("chrome", 0), ("dark mode", 0), ("wifi", 0), ("budget", 0), ("study", 0)] {
            let r = &f.run(q)[n];
            assert_eq!(use_key(&r.target, &f.widgets).as_ref(), Some(&r.key), "{q}");
        }
        assert_eq!(use_key(&Target::Clip { id: 1 }, &f.widgets), None);
    }

    #[test]
    fn made_up_controls_are_refused() {
        let f = Fixture::new();
        for what in [Control::WindowsPage { id: "nope".into() }, Control::VexPage { page: "../x".into() }, Control::OpenWidget { widget: "evil".into() }, Control::Volume { percent: 200 }] {
            assert!(validate("x", &Target::Command { action: Action::Control { what } }, &f.inputs()).is_err());
        }
    }
}

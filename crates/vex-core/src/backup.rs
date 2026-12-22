//! One file with everything worth taking to another PC or keeping safe.
//!
//! What is never in it: API keys and phone pairings (those live in Windows Credential Manager and belong to one PC),
//! clipboard history, screenshots and notifications.
//!
//! A backup is a file, and files come from anywhere. Everything in it goes through the same checks as input from the
//! page, and what would send data somewhere or start by itself is named before anything is restored.

use crate::{
    chat::Conversation,
    hub::{self, Catalog, Layout},
    launcher::store::{LauncherState, Remembered},
    routines::{Book, Routine},
    settings::{AiProvider, Settings},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const KIND: &str = "vex-backup";
const VERSION: u32 = 1;
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Settings,
    Widgets,
    Routines,
    Launcher,
    Chats,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widgets {
    pub layout: Layout,
    /// One document per widget: notes, tasks, cities, links.
    pub data: BTreeMap<String, Value>,
}

/// A part that is not in the file is `None`; restoring leaves what is here alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Backup {
    pub kind: String,
    pub version: u32,
    pub created_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Widgets>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routines: Option<Vec<Routine>>,
    /// Pinned apps. What was opened and searched for is not part of a backup.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launcher: Option<Vec<Remembered>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chats: Option<Vec<Conversation>>,
}

/// What the page shows before restoring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contents {
    pub created_ms: u64,
    pub parts: Vec<PartInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PartInfo {
    pub part: Part,
    pub detail: String,
    /// What the user should know before restoring this part.
    pub notes: Vec<String>,
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl Backup {
    pub fn new(created_ms: u64) -> Self {
        Self { kind: KIND.into(), version: VERSION, created_ms, ..Self::default() }
    }

    pub fn to_json(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec_pretty(self).map_err(|e| e.to_string())
    }

    /// Read a file and make every part safe to use. Unusable pieces are left out; a file that is no backup is refused.
    pub fn parse(text: &str, catalog: &Catalog) -> Result<Self, String> {
        let not_one = || "This is not a VEX backup, or it is damaged.".to_string();
        let head: Value = serde_json::from_str(text).map_err(|_| not_one())?;
        if head.get("kind").and_then(Value::as_str) != Some(KIND) {
            return Err(not_one());
        }
        if head.get("version").and_then(Value::as_u64).is_none_or(|v| v > u64::from(VERSION)) {
            return Err("This backup was made by a newer VEX. Update VEX, then restore it.".into());
        }
        let mut b: Backup = serde_json::from_value(head).map_err(|_| not_one())?;
        if let Some(s) = b.settings.take() {
            let clean = crate::store::parse(&s.to_string()).ok_or_else(not_one)?;
            b.settings = Some(serde_json::to_value(clean).map_err(|e| e.to_string())?);
        }
        if let Some(w) = &mut b.widgets {
            w.layout.sanitize(catalog);
            w.data.retain(|kind, v| hub::check_data(catalog, kind, v).is_ok());
        }
        if let Some(r) = b.routines.take() {
            b.routines = Some(Book { routines: r, ..Book::default() }.repaired().routines);
        }
        if let Some(pins) = b.launcher.take() {
            let mut s = LauncherState { pins, ..LauncherState::default() };
            s.sanitize();
            b.launcher = Some(s.pins);
        }
        if let Some(chats) = &mut b.chats {
            let mut seen = std::collections::HashSet::new();
            chats.retain(|c| !c.id.is_empty() && !c.messages.is_empty() && seen.insert(c.id.clone()));
            chats.truncate(crate::chat::MAX_CONVERSATIONS);
            for c in chats.iter_mut() {
                c.messages.truncate(crate::chat::MAX_MESSAGES);
            }
        }
        if b.parts().is_empty() {
            return Err("There is nothing to restore in this backup.".into());
        }
        Ok(b)
    }

    pub fn parts(&self) -> Vec<Part> {
        [
            (Part::Settings, self.settings.is_some()),
            (Part::Widgets, self.widgets.is_some()),
            (Part::Routines, self.routines.is_some()),
            (Part::Launcher, self.launcher.is_some()),
            (Part::Chats, self.chats.is_some()),
        ]
        .into_iter()
        .filter_map(|(p, there)| there.then_some(p))
        .collect()
    }

    pub fn settings(&self) -> Option<Settings> {
        serde_json::from_value(self.settings.clone()?).ok()
    }

    pub fn contents(&self, now: &Settings) -> Contents {
        let info = |part| {
            let (detail, notes) = match part {
                Part::Settings => ("Appearance, shortcuts and every other setting".to_string(), self.settings().map(|s| changes_to_know(now, &s)).unwrap_or_default()),
                Part::Widgets => {
                    let w = self.widgets.as_ref();
                    let notes = w.and_then(|w| w.data.get(hub::notes::KIND)).and_then(|v| v.get("notes")).and_then(Value::as_array).map_or(0, Vec::len);
                    let mut d = count(w.map_or(0, |w| w.layout.widgets.len()), "widget");
                    if notes > 0 {
                        d = format!("{d}, {}", count(notes, "note"));
                    }
                    (d, vec![])
                }
                Part::Routines => {
                    let r = self.routines.as_deref().unwrap_or_default();
                    let auto = r.iter().filter(|r| r.trigger.is_some() && r.enabled).count();
                    let notes = if auto > 0 { vec![format!("{} by {}. {} restored switched off, so you can look first.", if auto == 1 { "One starts".into() } else { format!("{auto} start") }, if auto == 1 { "itself" } else { "themselves" }, if auto == 1 { "It is" } else { "They are" })] } else { vec![] };
                    (count(r.len(), "routine"), notes)
                }
                Part::Launcher => (count(self.launcher.as_ref().map_or(0, Vec::len), "pinned app"), vec![]),
                Part::Chats => (count(self.chats.as_ref().map_or(0, Vec::len), "conversation"), vec![]),
            };
            PartInfo { part, detail, notes }
        };
        Contents { created_ms: self.created_ms, parts: self.parts().into_iter().map(info).collect() }
    }

    /// Routines from a file never start by themselves until the user has switched them on here.
    pub fn routines_waiting(&self) -> Option<Vec<Routine>> {
        self.routines.clone().map(|mut all| {
            for r in &mut all {
                r.enabled &= r.trigger.is_none();
            }
            all
        })
    }
}

/// Settings in the file that would send something somewhere, or open this PC to something, and do not do so now.
fn changes_to_know(now: &Settings, next: &Settings) -> Vec<String> {
    let mut v = Vec::new();
    if next.ai.provider != now.ai.provider && next.ai.provider != AiProvider::Ollama {
        v.push("The assistant will use another service.".to_string());
    }
    if next.ai.ollama_endpoint != now.ai.ollama_endpoint {
        v.push(format!("The Ollama address becomes {}.", next.ai.ollama_endpoint));
    }
    if next.ai.compatible_base_url != now.ai.compatible_base_url && !next.ai.compatible_base_url.is_empty() {
        v.push(format!("The AI server address becomes {}. A key saved for it is sent there.", next.ai.compatible_base_url));
    }
    for (turned_on, text) in [
        (next.lens.cloud && !now.lens.cloud, "Lens may send pictures to the assistant's service."),
        (next.lens.web_matches && !now.lens.web_matches, "Lens may look pictures up with Google."),
        (next.clipboard.enabled && !now.clipboard.enabled, "Clipboard history turns on."),
        (next.clipboard.persist && !now.clipboard.persist, "Clipboard history is kept on disk."),
        (next.clipboard.ai && !now.clipboard.ai, "Copied text may be sent to the assistant when you ask."),
        (next.notifications.enabled && !now.notifications.enabled, "Windows notifications appear on the island."),
        (next.connect.enabled && !now.connect.enabled, "VEX Connect turns on, so paired phones can reach this PC on your network."),
        (next.music.lyrics_online && !now.music.lyrics_online, "Song titles are sent to LRCLIB to find lyrics."),
    ] {
        if turned_on {
            v.push(text.to_string());
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn full() -> Value {
        json!({
            "kind": KIND, "version": 1, "createdMs": 5,
            "settings": {"appearance": {"theme": "light"}, "island": {"offsetX": 999999}},
            "widgets": {"layout": {"version": 1, "widgets": [{"kind": "notes", "size": "m"}, {"kind": "../evil", "size": "m"}]},
                        "data": {"notes": {"notes": [{"id": "a"}]}, "..\\..\\evil": {"x": 1}}},
            "routines": [
                {"id": "r1", "name": "Morning", "trigger": {"type": "time", "minute": 480}, "steps": [{"type": "message", "text": "Hi"}]},
                {"id": "r2", "name": "Bad", "steps": [{"type": "openPath", "path": "\\\\server\\share\\x.exe"}]},
                {"id": "r3", "name": "By hand", "steps": [{"type": "message", "text": "Hi"}]}
            ],
            "launcher": [{"id": "a", "name": "A", "kind": "desktop"}, {"id": "", "name": "", "kind": "desktop"}],
            "chats": [{"id": "c1", "title": "T", "messages": [{"role": "user", "content": "q"}]}, {"id": "c1", "title": "again", "messages": []}]
        })
    }
    fn read(v: &Value) -> Result<Backup, String> {
        Backup::parse(&v.to_string(), &Catalog::builtin())
    }

    #[test]
    fn everything_in_the_file_is_checked() {
        let b = read(&full()).unwrap();
        assert_eq!(b.settings().unwrap().island.offset_x, 4000);
        let w = b.widgets.as_ref().unwrap();
        assert_eq!(w.layout.widgets.len(), 1);
        assert_eq!(w.data.keys().collect::<Vec<_>>(), ["notes"], "no name can lead outside the folder");
        assert_eq!(b.routines.as_ref().unwrap().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Morning", "By hand"]);
        assert_eq!(b.launcher.as_ref().unwrap().len(), 1);
        assert_eq!(b.chats.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn a_backup_reads_back_as_it_was_written() {
        let b = read(&full()).unwrap();
        assert_eq!(Backup::parse(std::str::from_utf8(&b.to_json().unwrap()).unwrap(), &Catalog::builtin()).unwrap(), b);
    }

    #[test]
    fn routines_that_start_by_themselves_wait_for_the_user() {
        let b = read(&full()).unwrap();
        assert_eq!(b.routines_waiting().unwrap().iter().map(|r| r.enabled).collect::<Vec<_>>(), [false, true]);
        let c = b.contents(&Settings::default());
        let r = c.parts.iter().find(|p| p.part == Part::Routines).unwrap();
        assert_eq!((r.detail.as_str(), r.notes.len()), ("2 routines", 1));
    }

    #[test]
    fn what_would_send_data_somewhere_is_named_first() {
        let mut v = full();
        v["settings"] = json!({"ai": {"provider": "openai-compatible", "compatibleBaseUrl": "https://elsewhere.example/v1"}, "connect": {"enabled": true}, "lens": {"cloud": true}});
        let notes = read(&v).unwrap().contents(&Settings::default()).parts[0].notes.join("\n");
        for part in ["another service", "https://elsewhere.example/v1", "Lens may send", "VEX Connect"] {
            assert!(notes.contains(part), "{part} missing in {notes}");
        }
        assert!(read(&full()).unwrap().contents(&Settings::default()).parts[0].notes.is_empty());
    }

    #[test]
    fn other_files_are_refused_in_words() {
        let bad = |s: &str| Backup::parse(s, &Catalog::builtin()).unwrap_err();
        assert!(bad("not json").contains("not a VEX backup"));
        assert!(bad(r#"{"a":1}"#).contains("not a VEX backup"));
        assert!(bad(&json!({"kind": KIND, "version": 9}).to_string()).contains("newer VEX"));
        assert!(bad(&json!({"kind": KIND, "version": 1}).to_string()).contains("nothing to restore"));
    }

    #[test]
    fn parts_that_were_not_chosen_are_not_in_the_file() {
        let text = String::from_utf8(Backup::new(1).to_json().unwrap()).unwrap();
        for part in ["settings", "chats", "routines", "widgets", "launcher"] {
            assert!(!text.contains(part));
        }
    }
}

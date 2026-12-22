//! Reads short sentences: "start a 25-minute timer", "search for my recent PDFs", "find my copied text about invoices".
//!
//! These are fixed patterns, not a language model: the same text always means the same thing, nothing leaves the PC, and
//! text that fits no pattern is simply searched for as typed.

use super::{commands, files::FileKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// The same as typing this command.
    Command(String),
    /// Open something called this.
    Open(String),
    Files(FileAsk),
    /// Clipboard history with this in it; empty: the newest.
    Clips(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileAsk {
    pub text: String,
    pub kind: Option<FileKind>,
    /// File name endings without the dot; empty: any.
    pub ext: &'static [&'static str],
    pub recent: bool,
}

const KINDS: &[(&[&str], Option<FileKind>, &[&str])] = &[
    (&["pdf", "pdfs"], None, &["pdf"]),
    (&["spreadsheet", "spreadsheets", "excel", "xlsx", "csv"], None, &["xls", "xlsx", "xlsm", "csv", "ods"]),
    (&["presentation", "presentations", "slides", "powerpoint", "powerpoints", "pptx"], None, &["ppt", "pptx", "odp"]),
    (&["word", "docx"], None, &["doc", "docx", "odt", "rtf"]),
    (&["document", "documents", "docs"], Some(FileKind::Document), &[]),
    (&["photo", "photos", "picture", "pictures", "image", "images", "screenshots"], Some(FileKind::Image), &[]),
    (&["video", "videos", "movie", "movies"], Some(FileKind::Video), &[]),
    (&["song", "songs", "music", "audio"], Some(FileKind::Audio), &[]),
    (&["zip", "zips", "archive", "archives"], Some(FileKind::Archive), &[]),
    (&["folder", "folders"], Some(FileKind::Folder), &[]),
    (&["file", "files"], None, &[]),
];
const RECENT: &[&str] = &["recent", "recently", "latest", "newest", "last"];
const FIND: &[&str] = &["search for", "search", "find", "look for", "where is", "where are", "where's", "show me", "show", "list", "get"];
/// Words that say nothing about which file is meant.
const FILE_FILLER: &[&str] = &["my", "the", "a", "an", "me", "all", "any", "some", "called", "named", "about", "with", "of", "from", "for", "in", "on", "used", "opened", "edited"];

fn strip<'a>(t: &'a str, starts: &[&str]) -> Option<&'a str> {
    starts.iter().find_map(|s| t.strip_prefix(s)).filter(|r| r.is_empty() || r.starts_with([' ', ':'])).map(|r| r.trim_start_matches(':').trim())
}

/// Lower case, without politeness and end punctuation.
fn tidy(q: &str) -> String {
    let mut t = q.trim().trim_end_matches(['.', '!', '?', ',']).to_lowercase();
    loop {
        let shorter = ["hey vex", "ok vex", "vex,", "please", "can you", "could you", "would you", "i want to", "i'd like to"].iter().find_map(|p| t.strip_prefix(p)).filter(|r| r.starts_with([' ', ','])).map(|r| r.trim_start_matches([' ', ',']).to_string());
        match shorter {
            Some(s) => t = s,
            None => break,
        }
    }
    t.strip_suffix(" please").map(str::to_string).unwrap_or(t)
}

fn number_word(w: &str) -> Option<u32> {
    const N: [&str; 20] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"];
    N.iter().position(|n| *n == w).map(|i| i as u32 + 1).or(match w {
        "thirty" => Some(30),
        "forty" => Some(40),
        "fifty" => Some(50),
        "sixty" => Some(60),
        _ => None,
    })
}

/// "start a 25-minute timer called tea" -> "timer 25 minute tea".
fn timer(t: &str) -> Option<String> {
    let reminder = strip(t, &["remind me in", "remind me", "wake me in", "alert me in"]);
    let words: Vec<String> = t.replace("half an hour", "30 minutes").replace("half hour", "30 minutes").replace("an hour", "1 hour").replace("a minute", "1 minute").replace(['-', ','], " ").split_whitespace().map(|w| number_word(w).map_or_else(|| w.to_string(), |n| n.to_string())).collect();
    let about_timer = words.iter().any(|w| matches!(w.as_str(), "timer" | "countdown"));
    if !(about_timer || reminder.is_some()) || words[0] == "timer" && words.len() > 1 && words[1].starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let from = words.iter().position(|w| w.starts_with(|c: char| c.is_ascii_digit()))?;
    let to = (from + 1..=words.len().min(from + 6)).rev().find(|n| commands::parse_timer(&words[from..*n].join(" ")).is_ok_and(|(_, label)| label.is_empty()))?;
    let skip = ["start", "set", "create", "make", "run", "begin", "a", "an", "timer", "countdown", "for", "me", "remind", "wake", "alert", "in", "called", "named", "to", "of", "new", "and"];
    // The label keeps its small words: only what leads up to it is dropped.
    let after: Vec<&str> = words[to..].iter().map(String::as_str).skip_while(|w| skip.contains(w)).filter(|w| !matches!(*w, "timer" | "countdown")).collect();
    let before: Vec<&str> = words[..from].iter().map(String::as_str).filter(|w| !skip.contains(w)).collect();
    Some(format!("timer {} {} {}", words[from..to].join(" "), before.join(" "), after.join(" ")).split_whitespace().collect::<Vec<_>>().join(" "))
}

fn clips(t: &str) -> Option<String> {
    let words: Vec<&str> = t.split_whitespace().collect();
    let about = words.iter().any(|w| matches!(*w, "copied" | "clipboard" | "clip" | "clips"));
    if !about || words.iter().any(|w| matches!(*w, "settings" | "clear")) {
        return None;
    }
    let drop = ["find", "search", "show", "open", "get", "list", "for", "my", "the", "me", "i", "copied", "clipboard", "clip", "clips", "history", "text", "what", "did", "copy", "that", "in", "about", "with", "from", "a", "last", "recent", "recently", "contains", "containing", "thing", "things"];
    Some(words.into_iter().filter(|w| !drop.contains(w)).collect::<Vec<_>>().join(" "))
}

fn files(t: &str) -> Option<FileAsk> {
    let asked = strip(t, FIND);
    let rest = asked.unwrap_or(t);
    let mut ask = FileAsk::default();
    let mut named_kind = false;
    let mut text = Vec::new();
    for w in rest.split_whitespace() {
        if RECENT.contains(&w) {
            ask.recent = true;
        } else if let Some((_, kind, ext)) = KINDS.iter().find(|k| k.0.contains(&w)) {
            named_kind = true;
            if ask.kind.is_none() && ask.ext.is_empty() {
                (ask.kind, ask.ext) = (*kind, ext);
            }
        } else if !FILE_FILLER.contains(&w) {
            text.push(w);
        }
    }
    // "music" or "word" alone is a name to look for; it is a question about files only with "recent" or a finding word.
    if !named_kind || (asked.is_none() && !ask.recent) {
        return None;
    }
    ask.text = text.join(" ");
    // "find files" with nothing else means the newest ones.
    ask.recent |= ask.text.is_empty();
    Some(ask)
}

pub fn parse(q: &str) -> Option<Intent> {
    let t = tidy(q);
    if t.is_empty() || t.chars().count() > 200 {
        return None;
    }
    if let Some(cmd) = timer(&t) {
        return Some(Intent::Command(cmd));
    }
    if let Some(note) = strip(&t, &["take a note", "make a note", "write a note", "remind me to"]).filter(|n| !n.is_empty()) {
        // Keep the note as it was typed, not in lower case.
        let kept: String = q.trim().chars().skip(q.trim().chars().count().saturating_sub(note.chars().count())).collect();
        let kept = if kept.to_lowercase() == note { kept } else { note.to_string() };
        return Some(Intent::Command(format!("note {}", kept.trim_start_matches([':', ' ']))));
    }
    if let Some(text) = clips(&t) {
        return Some(Intent::Clips(text));
    }
    if let Some(ask) = files(&t) {
        return Some(Intent::Files(ask));
    }
    if let Some(name) = strip(&t, &["open", "launch", "start", "run", "go to"]).filter(|n| !n.is_empty()) {
        return Some(Intent::Open(name.strip_prefix("the ").or(name.strip_prefix("my ")).unwrap_or(name).to_string()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_in_a_sentence() {
        for (q, want) in [
            ("Start a 25-minute timer.", "timer 25 minute"),
            ("set a timer for 10 minutes", "timer 10 minutes"),
            ("start a timer for 1 hour 30 minutes called pasta", "timer 1 hour 30 minutes pasta"),
            ("Remind me in ten minutes to call mum", "timer 10 minutes call mum"),
            ("half an hour timer", "timer 30 minutes"),
            ("please set a five minute tea timer", "timer 5 minute tea"),
        ] {
            assert_eq!(parse(q), Some(Intent::Command(want.into())), "{q}");
            assert!(commands::parse_timer(want.strip_prefix("timer ").unwrap()).is_ok(), "{want}");
        }
        for q in ["timer 10 minutes tea", "timer", "egg timer app"] {
            assert!(!matches!(parse(q), Some(Intent::Command(_))), "{q}");
        }
    }

    #[test]
    fn files_by_kind_and_age() {
        let pdf = |text: &str, recent| Intent::Files(FileAsk { text: text.into(), ext: &["pdf"], recent, ..Default::default() });
        assert_eq!(parse("Search for my recent PDFs."), Some(pdf("", true)));
        assert_eq!(parse("recent pdfs"), Some(pdf("", true)));
        assert_eq!(parse("find the invoice pdf"), Some(pdf("invoice", false)));
        assert_eq!(parse("show my latest photos from japan"), Some(Intent::Files(FileAsk { text: "japan".into(), kind: Some(FileKind::Image), recent: true, ..Default::default() })));
        assert_eq!(parse("find files"), Some(Intent::Files(FileAsk { recent: true, ..Default::default() })));
        for q in ["music", "word", "photos", "pdf", "search cats", "recent"] {
            assert!(!matches!(parse(q), Some(Intent::Files(_))), "{q}");
        }
    }

    #[test]
    fn the_clipboard() {
        assert_eq!(parse("Find my copied text."), Some(Intent::Clips(String::new())));
        assert_eq!(parse("clipboard"), Some(Intent::Clips(String::new())));
        assert_eq!(parse("what did I copy about invoices in the clipboard"), Some(Intent::Clips("invoices".into())));
        assert_eq!(parse("clipboard settings"), None);
    }

    #[test]
    fn opening_things_and_notes() {
        assert_eq!(parse("Open Chrome."), Some(Intent::Open("chrome".into())));
        assert_eq!(parse("can you launch the calculator?"), Some(Intent::Open("calculator".into())));
        assert_eq!(parse("open"), None);
        assert_eq!(parse("Take a note: Call Anna"), Some(Intent::Command("note Call Anna".into())));
        assert_eq!(parse("visual studio"), None);
        assert_eq!(parse("starting"), None);
    }
}

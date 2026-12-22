//! Fuzzy matching and ordering for launcher results.
//!
//! Scores favour, in order: an exact name, a name that starts with the query, a word that starts with
//! the query, the first letters of the words ("vsc"), a substring, words in any order, an in-order subsequence, and
//! finally words with a typing mistake in them ("chorme").

/// How well `query` matches `name`; `None` means no match. Higher is better.
pub fn score(query: &str, name: &str) -> Option<u32> {
    Query::new(query).score(name)
}

fn lower(s: &str) -> String {
    if s.is_ascii() { s.to_ascii_lowercase() } else { s.to_lowercase() }
}

/// The typed text, prepared once for a whole list of names.
pub struct Query {
    text: String,
    len: usize,
    words: Vec<String>,
    /// Without spaces.
    letters: Vec<char>,
}

impl Query {
    pub fn new(query: &str) -> Self {
        let text = lower(query.trim());
        Self { len: text.chars().count(), words: words(&text).map(str::to_string).collect(), letters: text.chars().filter(|c| !c.is_whitespace()).collect(), text }
    }

    pub fn score(&self, name: &str) -> Option<u32> {
        if self.text.is_empty() {
            return None;
        }
        score_prepared(self, &lower(name))
    }
}

fn score_prepared(query: &Query, n: &str) -> Option<u32> {
    let q = query.text.as_str();
    if n == q {
        return Some(1000);
    }
    if n.starts_with(q) {
        // shorter names are closer to the query
        return Some(800 + 100u32.saturating_sub(n.chars().count().saturating_sub(query.len) as u32).min(100));
    }
    if n.split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && w.starts_with(q)) {
        return Some(600);
    }
    let qw = &query.words;
    if qw.len() == 1 && q.len() >= 2 && has_initials(n, q) {
        return Some(560);
    }
    if n.contains(q) {
        return Some(400);
    }
    // "code visual", "budget 2026 final": every typed word starts a word of the name
    if qw.len() > 1 && qw.iter().all(|w| words(n).any(|x| x.starts_with(w.as_str()))) {
        return Some(380);
    }
    // subsequence: every query character appears in order; fewer gaps score higher
    let qc = &query.letters;
    if qc.len() < 2 {
        return None;
    }
    let mut qi = 0;
    let mut gaps = 0u32;
    let mut last: Option<usize> = None;
    for (i, c) in n.chars().enumerate() {
        if qi < qc.len() && c == qc[qi] {
            if let Some(l) = last {
                if i > l + 1 {
                    gaps += 1;
                }
            }
            last = Some(i);
            qi += 1;
        }
    }
    // Letters scattered over a long name mean nothing.
    if qi == qc.len() && gaps as usize <= (qc.len() / 2).max(2) {
        return Some(200u32.saturating_sub(gaps * 20));
    }
    // A slip of the finger: every typed word is a word of the name with a letter wrong, missing, extra or swapped.
    (!qw.is_empty() && qw.iter().any(|w| allowed(w) > 0) && qw.iter().all(|w| words(n).any(|x| x.starts_with(w.as_str()) || close(w, x)))).then_some(150)
}

fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether the words of `n` start with the letters of `q`, one each.
fn has_initials(n: &str, q: &str) -> bool {
    let mut first = words(n).filter_map(|w| w.chars().next());
    q.chars().all(|c| first.next() == Some(c))
}

/// How many mistakes a typed word may have. Short words would match nearly anything.
fn allowed(w: &str) -> usize {
    match w.chars().count() {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// `typed` is `word`, or the start of it, with at most the allowed number of mistakes. The first letter must be right:
/// people rarely miss it, and it rules out most of the names at once.
fn close(typed: &str, word: &str) -> bool {
    let max = allowed(typed);
    if max == 0 || typed.chars().next() != word.chars().next() {
        return false;
    }
    let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), word.chars().take(typed.chars().count() + max).collect());
    if b.len() + max < a.len() {
        return false;
    }
    // Distance with swapped neighbours, keeping three rows; the best cell of the last row allows the word to go on.
    let (mut before, mut prev): (Vec<usize>, Vec<usize>) = (vec![0; b.len() + 1], (0..=b.len()).collect());
    for i in 1..=a.len() {
        let mut row = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        before = std::mem::replace(&mut prev, row);
    }
    prev.into_iter().min().is_some_and(|d| d <= max)
}

/// An item with its final ordering key.
#[derive(Debug, Clone, PartialEq)]
pub struct Ranked<T> {
    pub item: T,
    pub score: u32,
}

/// Rank items by name match plus a caller-supplied boost (pins, recency). Stable for equal scores
/// by name, truncated to `limit`.
pub fn rank<T: Clone>(items: &[T], query: &str, name: impl Fn(&T) -> &str, boost: impl Fn(&T) -> u32, limit: usize) -> Vec<Ranked<T>> {
    let query = Query::new(query);
    let mut out: Vec<Ranked<T>> = items
        .iter()
        .filter_map(|it| query.score(name(it)).map(|s| Ranked { item: it.clone(), score: s + boost(it) }))
        .collect();
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| name(&a.item).to_lowercase().cmp(&name(&b.item).to_lowercase())));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_tiers_are_ordered() {
        let exact = score("chrome", "Chrome").unwrap();
        let prefix = score("chro", "Chrome").unwrap();
        let word = score("studio", "Visual Studio Code").unwrap();
        let sub = score("sual", "Visual Studio Code").unwrap();
        let initials = score("vsc", "Visual Studio Code").unwrap();
        let fuzzy = score("vscode", "Visual Studio Code").unwrap();
        assert!(exact > prefix && prefix > word && word > initials && initials > sub && sub > fuzzy);
    }

    #[test]
    fn no_match_and_empty_query() {
        assert_eq!(score("zzz", "Chrome"), None);
        assert_eq!(score("", "Chrome"), None);
        assert_eq!(score("   ", "Chrome"), None);
        assert_eq!(score("q", "Chrome"), None);
    }

    #[test]
    fn case_insensitive_and_unicode_safe() {
        assert!(score("CHROME", "chrome").is_some());
        assert!(score("zoë", "Zoë Player").is_some());
        assert!(score("ÉCOLE", "école").is_some());
    }

    #[test]
    fn shorter_prefix_match_wins() {
        assert!(score("note", "Notepad").unwrap() > score("note", "Notepad++ Portable Edition").unwrap());
    }

    #[test]
    fn rank_orders_boosts_and_limits() {
        let apps = vec!["Notepad", "Notes", "OneNote", "Calculator"];
        let r = rank(&apps, "note", |a| a, |a| if *a == "OneNote" { 500 } else { 0 }, 3);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].item, "OneNote", "a pin/recency boost lifts it above prefix matches");
        assert!(!r.iter().any(|x| x.item == "Calculator"));
        let plain = rank(&apps, "note", |a| a, |_| 0, 10);
        let names: Vec<_> = plain.iter().map(|x| x.item).collect();
        assert_eq!(names[0], "Notes", "shortest prefix match first");
    }

    #[test]
    fn rank_is_deterministic_for_ties() {
        let items = vec!["beta app", "alpha app"];
        let r = rank(&items, "app", |a| a, |_| 0, 10);
        assert_eq!(r[0].item, "alpha app");
    }

    #[test]
    fn typing_mistakes_still_find_it() {
        for (q, n) in [("chorme", "Google Chrome"), ("spotfiy", "Spotify"), ("visaul studio", "Visual Studio Code"), ("calcultor", "Calculator"), ("whatsup", "WhatsApp"), ("powrpoint", "PowerPoint"), ("budgte", "budget 2026.xlsx")] {
            let s = score(q, n).unwrap_or_else(|| panic!("{q} should find {n}"));
            assert!(s < 400, "{q}: a guess must rank below a real match, was {s}");
        }
        for (q, n) in [("word", "World"), ("cat", "Car"), ("paint", "Point of Sale"), ("zoom", "Room"), ("steam", "Notes")] {
            assert!(score(q, n).is_none_or(|s| s <= 200), "{q} / {n}");
        }
        assert_eq!(score("zzzz", "Google Chrome"), None);
        assert_eq!(score("spotify", "Notepad"), None);
    }

    #[test]
    fn initials_and_word_order() {
        assert!(score("vsc", "Visual Studio Code") > score("vsc", "Vise caps"));
        assert!(score("code visual", "Visual Studio Code").is_some());
        assert_eq!(score("aeiou", "a very long expression in our unread file"), None, "scattered letters are no match");
    }

    #[test]
    fn a_large_index_is_searched_in_an_instant() {
        let names: Vec<String> = (0..60_000).map(|i| format!("Quarterly report {i} final version.docx")).collect();
        let t = std::time::Instant::now();
        let q = Query::new("chorme");
        let n = names.iter().filter(|n| q.score(n).is_some()).count();
        let ms = t.elapsed().as_millis();
        assert_eq!(n, 0);
        println!("60,000 names: {ms} ms");
        assert!(ms < 1500, "was {ms} ms (debug build)");
    }
}

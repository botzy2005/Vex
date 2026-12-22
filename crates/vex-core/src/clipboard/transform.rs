//! "Use as": turn a copied text into another form before it goes back on the clipboard.
//!
//! Everything here is local, pure and bounded by the history's own text limit. `offers` runs each transform and keeps
//! only the ones that apply *and* change something, so the list is short and every entry on it does something.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transform {
    /// Tidy JSON.
    JsonPretty,
    JsonCompact,
    /// Rows copied from a spreadsheet, as a Markdown table.
    MarkdownTable,
    /// Links without tracking parameters.
    CleanLinks,
    /// Only the web addresses / mail addresses in the text.
    Links,
    Emails,
    /// Trailing spaces, odd spaces and runs of empty lines removed.
    CleanUp,
    /// Markdown marks removed.
    PlainText,
    OneLine,
    BulletList,
    CodeBlock,
    SortLines,
    UniqueLines,
    SentenceCase,
    TitleCase,
    Upper,
    Lower,
}

/// In the order they are offered: the most specific first.
pub const ALL: [Transform; 17] = [
    Transform::JsonPretty,
    Transform::JsonCompact,
    Transform::MarkdownTable,
    Transform::CleanLinks,
    Transform::Links,
    Transform::Emails,
    Transform::CleanUp,
    Transform::PlainText,
    Transform::OneLine,
    Transform::BulletList,
    Transform::CodeBlock,
    Transform::SortLines,
    Transform::UniqueLines,
    Transform::SentenceCase,
    Transform::TitleCase,
    Transform::Upper,
    Transform::Lower,
];

/// How much of a result the page is given to look at. The full text is made again, natively, when it is copied.
const PREVIEW_CHARS: usize = 1_200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub transform: Transform,
    pub preview: String,
    /// The preview is only the beginning.
    pub more: bool,
}

/// What an entry can be used as, with a look at each result.
pub fn previews(text: &str) -> Vec<Offer> {
    ALL.into_iter()
        .filter_map(|t| apply(t, text).map(|out| (t, out)))
        .map(|(transform, out)| {
            let end = out.char_indices().nth(PREVIEW_CHARS).map(|(i, _)| i);
            Offer { transform, more: end.is_some(), preview: out[..end.unwrap_or(out.len())].to_string() }
        })
        .collect()
}

/// The transforms that would do something to this text.
#[cfg(test)]
fn offers(text: &str) -> Vec<Transform> {
    ALL.into_iter().filter(|t| apply(*t, text).is_some()).collect()
}

/// The transformed text, or `None` when the transform does not apply or would change nothing.
pub fn apply(t: Transform, text: &str) -> Option<String> {
    let out = match t {
        Transform::JsonPretty => json(text, true),
        Transform::JsonCompact => json(text, false),
        Transform::MarkdownTable => markdown_table(text),
        Transform::CleanLinks => clean_links(text),
        Transform::Links => only(text, |w| is_link(w).then(|| w.to_string())),
        Transform::Emails => only(text, email),
        Transform::CleanUp => Some(clean_up(text)),
        Transform::PlainText => Some(plain_text(text)),
        Transform::OneLine => Some(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        Transform::BulletList => lines_of(text).map(|l| l.iter().map(|x| format!("- {}", strip_bullet(x))).collect::<Vec<_>>().join("\n")),
        Transform::CodeBlock => (text.trim().lines().count() > 1 && !text.contains("```")).then(|| format!("```\n{}\n```", text.trim_matches('\n').trim_end())),
        Transform::SortLines => lines_of(text).map(|mut l| {
            l.sort_by_key(|x| x.to_lowercase());
            l.join("\n")
        }),
        Transform::UniqueLines => lines_of(text).map(|l| {
            let mut seen = std::collections::HashSet::new();
            l.into_iter().filter(|x| seen.insert(*x)).collect::<Vec<_>>().join("\n")
        }).filter(|out| out.lines().count() < text.lines().filter(|l| !l.trim().is_empty()).count()),
        Transform::SentenceCase => Some(sentence_case(text)),
        Transform::TitleCase => (text.trim().chars().count() <= 200).then(|| title_case(text)),
        Transform::Upper => Some(text.to_uppercase()),
        Transform::Lower => Some(text.to_lowercase()),
    }?;
    (!out.trim().is_empty() && out != text).then_some(out)
}

/// Re-space valid JSON. Works on the text rather than on parsed values, so key order, repeated keys and the exact way
/// numbers are written (`1.0`, 20-digit ids) survive.
fn json(text: &str, pretty: bool) -> Option<String> {
    let t = text.trim();
    // A bare number or word is valid JSON, but nobody wants it "tidied".
    if !t.starts_with(['{', '[']) || serde_json::from_str::<serde::de::IgnoredAny>(t).is_err() {
        return None;
    }
    let mut out = String::with_capacity(t.len() * 2);
    let mut depth = 0usize;
    let newline = |out: &mut String, depth: usize| {
        if pretty {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        }
    };
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(c) = chars.next() {
                    out.push(c);
                    match c {
                        '\\' => out.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            '{' | '[' => {
                out.push(c);
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                if let Some(close) = chars.next_if(|c| matches!(c, '}' | ']')) {
                    out.push(close);
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(if pretty { ": " } else { ":" }),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    Some(out)
}

/// Two or more non-empty lines.
fn lines_of(text: &str) -> Option<Vec<&str>> {
    let l: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    (l.len() >= 2).then_some(l)
}

fn strip_bullet(line: &str) -> &str {
    let t = line.trim_start();
    for mark in ["- ", "* ", "+ ", "• ", "– "] {
        if let Some(rest) = t.strip_prefix(mark) {
            return rest.trim_start();
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if (1..=3).contains(&digits) {
        if let Some(rest) = t[digits..].strip_prefix(". ").or_else(|| t[digits..].strip_prefix(") ")) {
            return rest.trim_start();
        }
    }
    t
}

fn markdown_table(text: &str) -> Option<String> {
    let rows: Vec<Vec<String>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim_end_matches('\r').split('\t').map(|c| c.trim().replace('|', "\\|")).collect())
        .collect();
    let cols = rows.first()?.len();
    if rows.len() < 2 || cols < 2 || rows.iter().any(|r| r.len() != cols) {
        return None;
    }
    let line = |r: &[String]| format!("| {} |", r.join(" | "));
    let mut out = vec![line(&rows[0]), format!("|{}", " --- |".repeat(cols))];
    out.extend(rows[1..].iter().map(|r| line(r)));
    Some(out.join("\n"))
}

fn is_link(w: &str) -> bool {
    ["http://", "https://"].iter().any(|p| w.len() > p.len() && w.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)))
}

/// Words with the punctuation that usually surrounds an address in a sentence taken off.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`' | '|'))
        .map(|w| w.trim_start_matches(['(', '[', '{', ',', ';']))
        // "[docs](https://…)": what matters starts at the address.
        .map(|w| w.find("http://").or_else(|| w.find("https://")).map_or(w, |i| &w[i..]))
        .map(|w| {
            let w = w.trim_end_matches(['.', ',', ';', ':', '!', '?', ']', '}']);
            // A closing bracket belongs to the address only when it was opened inside it.
            let extra = w.matches(')').count().saturating_sub(w.matches('(').count());
            let closing = w.len() - w.trim_end_matches(')').len();
            &w[..w.len() - extra.min(closing)]
        })
        .filter(|w| !w.is_empty())
}

/// One match per line, without repeats. `None` when there are none, or when the text is nothing but one match already.
fn only(text: &str, pick: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut found: Vec<String> = Vec::new();
    for w in words(text) {
        if let Some(m) = pick(w) {
            if !found.contains(&m) {
                found.push(m);
            }
        }
    }
    (!found.is_empty() && found.join("\n") != text.trim()).then(|| found.join("\n"))
}

fn email(w: &str) -> Option<String> {
    let w = w.strip_prefix("mailto:").unwrap_or(w);
    let (name, host) = w.split_once('@')?;
    let ok = |s: &str, extra: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || extra.contains(c));
    (ok(name, "._%+-") && ok(host, ".-") && host.contains('.') && !host.starts_with('.') && !host.ends_with('.')).then(|| w.to_string())
}

/// Query parameters that only say where a click came from.
fn is_tracking(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.starts_with("utm_")
        || matches!(
            k.as_str(),
            "fbclid" | "gclid" | "dclid" | "gbraid" | "wbraid" | "msclkid" | "mc_cid" | "mc_eid" | "igshid" | "igsh" | "twclid" | "ttclid" | "yclid" | "_hsenc" | "_hsmi" | "mkt_tok" | "oly_enc_id" | "oly_anon_id" | "vero_id" | "ref_src" | "ref_url"
        )
}

fn clean_link(url: &str) -> Option<String> {
    let (rest, fragment) = url.split_once('#').map_or((url, None), |(a, b)| (a, Some(b)));
    let (base, query) = rest.split_once('?')?;
    let kept: Vec<&str> = query.split('&').filter(|p| !is_tracking(p.split('=').next().unwrap_or(""))).collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    Some(out)
}

fn clean_links(text: &str) -> Option<String> {
    let mut out = text.to_string();
    let mut changed = false;
    // Longest first, so an address that is the start of another one cannot break it.
    let mut links: Vec<&str> = words(text).filter(|w| is_link(w)).collect();
    links.sort_by_key(|l| std::cmp::Reverse(l.len()));
    links.dedup();
    for l in links {
        if let Some(c) = clean_link(l) {
            out = out.replace(l, &c);
            changed = true;
        }
    }
    changed.then_some(out)
}

fn clean_up(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut empty = 0;
    for l in text.lines() {
        let l: String = l
            .chars()
            .filter(|c| !matches!(c, '\u{200b}' | '\u{200c}' | '\u{2060}' | '\u{feff}' | '\u{ad}'))
            .map(|c| if matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}') { ' ' } else { c })
            .collect();
        let l = l.trim_end();
        // Indentation stays; repeated spaces inside the line go.
        let indent: String = l.chars().take_while(|c| c.is_whitespace()).collect();
        let body = l[indent.len()..].split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        if body.is_empty() {
            empty += 1;
            continue;
        }
        if empty > 0 && !out.is_empty() {
            out.push(String::new());
        }
        empty = 0;
        out.push(format!("{indent}{body}"));
    }
    out.join("\n")
}

/// Remove paired marks (`**bold**`) while leaving a lone one (`2 * 3`, `snake_case`) alone.
fn unwrap_marks(line: &str, mark: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find(mark) {
        let after = &rest[start + mark.len()..];
        let opens = !after.starts_with(char::is_whitespace) && !rest[..start].ends_with(char::is_alphanumeric);
        let close = after.find(mark).filter(|e| *e > 0 && !after[..*e].ends_with(char::is_whitespace) && !after[*e + mark.len()..].starts_with(char::is_alphanumeric));
        match (opens, close) {
            (true, Some(end)) => {
                out.push_str(&rest[..start]);
                out.push_str(&after[..end]);
                rest = &after[end + mark.len()..];
            }
            _ => {
                out.push_str(&rest[..start + mark.len()]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `[text](url)` and `![alt](url)` become their text.
fn unwrap_links(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let Some(mid) = rest[open..].find("](").map(|i| i + open) else { break };
        let Some(close) = rest[mid..].find(')').map(|i| i + mid) else { break };
        let before = rest[..open].strip_suffix('!').unwrap_or(&rest[..open]);
        out.push_str(before);
        out.push_str(&rest[open + 1..mid]);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn plain_text(text: &str) -> String {
    let mut code = false;
    let mut out = Vec::new();
    for l in text.lines() {
        if l.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            out.push(l.to_string());
            continue;
        }
        let mut s = l;
        let hashes = s.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && s[hashes..].starts_with(' ') {
            s = s[hashes..].trim_start();
        }
        s = s.strip_prefix("> ").unwrap_or(s);
        let mut s = unwrap_links(s);
        for m in ["**", "__", "~~", "`", "*", "_"] {
            s = unwrap_marks(&s, m);
        }
        out.push(s);
    }
    out.join("\n")
}

fn capitalise(word: &str) -> String {
    let mut c = word.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn title_case(text: &str) -> String {
    text.split(' ').map(|w| capitalise(&w.to_lowercase())).collect::<Vec<_>>().join(" ")
}

/// Capital at each sentence start, the rest in lower case. A text that is already mixed case only gets its starts fixed,
/// so names keep their capitals.
fn sentence_case(text: &str) -> String {
    let shouting = text.chars().any(char::is_alphabetic) && !text.chars().any(char::is_lowercase);
    let base = if shouting { text.to_lowercase() } else { text.to_string() };
    let mut start = true;
    let mut ended = false;
    base.chars()
        .flat_map(|c| {
            let up = start && c.is_alphabetic();
            if c.is_alphanumeric() {
                start = false;
                ended = false;
            } else if matches!(c, '.' | '!' | '?') {
                ended = true;
            } else if c == '\n' || (ended && c.is_whitespace()) {
                start = true;
            }
            if up { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Transform::*;

    fn a(t: Transform, s: &str) -> String {
        apply(t, s).unwrap_or_else(|| panic!("{t:?} did not apply to {s:?}"))
    }

    #[test]
    fn json_is_tidied_and_compacted_but_only_real_json() {
        assert_eq!(a(JsonPretty, r#"{"b":1,"a":[1,2]}"#), "{\n  \"b\": 1,\n  \"a\": [\n    1,\n    2\n  ]\n}");
        assert_eq!(a(JsonCompact, "{\n  \"a\": 1\n}"), r#"{"a":1}"#);
        assert_eq!(a(JsonPretty, r#"{"id":12345678901234567890123,"v":1.0,"s":"a, {b}: \"c\" \\","e":[ ],"o":{}}"#),
            "{\n  \"id\": 12345678901234567890123,\n  \"v\": 1.0,\n  \"s\": \"a, {b}: \\\"c\\\" \\\\\",\n  \"e\": [],\n  \"o\": {}\n}", "values keep the way they were written");
        for no in ["42", "true", "{oops}", "hello"] {
            assert_eq!(apply(JsonPretty, no), None, "{no}");
        }
    }

    #[test]
    fn spreadsheet_rows_become_a_table() {
        assert_eq!(a(MarkdownTable, "Name\tAge\r\nAda\t36\r\nA|B\t1\r\n"), "| Name | Age |\n| --- | --- |\n| Ada | 36 |\n| A\\|B | 1 |");
        assert_eq!(apply(MarkdownTable, "one\ttwo"), None, "a single row is not a table");
        assert_eq!(apply(MarkdownTable, "a\tb\nc"), None, "uneven rows are not a table");
    }

    #[test]
    fn tracking_parameters_go_and_the_rest_of_the_link_stays() {
        assert_eq!(a(CleanLinks, "https://x.org/a?utm_source=n&id=7&fbclid=Z#top"), "https://x.org/a?id=7#top");
        assert_eq!(a(CleanLinks, "See (https://x.org/?gclid=1), ok."), "See (https://x.org/), ok.");
        assert_eq!(apply(CleanLinks, "https://x.org/a?id=7"), None);
        assert_eq!(a(CleanLinks, "https://x.org/?utm_a=1 https://x.org/?utm_a=12"), "https://x.org/ https://x.org/");
    }

    #[test]
    fn links_and_addresses_are_picked_out_once() {
        let t = "Docs: [here](https://a.io/x_(y)), again https://b.io/. Mail ada@example.org, ADA <ada@example.org>; not@valid";
        assert_eq!(a(Links, t), "https://a.io/x_(y)\nhttps://b.io/");
        assert_eq!(a(Emails, t), "ada@example.org");
        assert_eq!(apply(Links, "https://only.one/"), None, "already just a link");
        assert_eq!(apply(Emails, "no addresses @ all"), None);
    }

    #[test]
    fn clean_up_keeps_indentation_and_paragraphs() {
        assert_eq!(a(CleanUp, "\n\nHello\u{a0}  world \t\n\n\n\n    if x:  y\u{200b}\n"), "Hello world\n\n    if x: y");
        assert_eq!(apply(CleanUp, "Already\n\nclean"), None);
    }

    #[test]
    fn markdown_marks_go_but_ordinary_symbols_stay() {
        assert_eq!(a(PlainText, "# Title\n> **Bold** and *it*, `code`, [docs](https://a.io) ![pic](p.png)\n- item"), "Title\nBold and it, code, docs pic\n- item");
        assert_eq!(apply(PlainText, "2 * 3 * 4 and snake_case_name, a ** b"), None);
        assert_eq!(a(PlainText, "```rust\nlet *x* = 1;\n```"), "let *x* = 1;", "code is left alone");
    }

    #[test]
    fn line_tools() {
        assert_eq!(a(OneLine, "a\n  b\t c "), "a b c");
        assert_eq!(a(BulletList, "one\n* two\n3. three\n\n• four"), "- one\n- two\n- three\n- four");
        assert_eq!(a(SortLines, "pear\nApple\nfig"), "Apple\nfig\npear");
        assert_eq!(a(UniqueLines, "a\nb\na"), "a\nb");
        assert_eq!(apply(UniqueLines, "a\n\nb"), None, "nothing repeated");
        assert_eq!(a(CodeBlock, "x = 1\ny = 2\n"), "```\nx = 1\ny = 2\n```");
        assert_eq!(apply(BulletList, "just one line"), None);
    }

    #[test]
    fn letter_case() {
        assert_eq!(a(SentenceCase, "STOP NOW. WHY? É BIEN"), "Stop now. Why? É bien");
        assert_eq!(a(SentenceCase, "ask Ada about v2.0 today. thanks"), "Ask Ada about v2.0 today. Thanks", "names and numbers survive");
        assert_eq!(a(TitleCase, "the quick FOX"), "The Quick Fox");
        assert_eq!(a(Upper, "straße"), "STRASSE");
        assert_eq!(apply(Lower, "done"), None);
    }

    #[test]
    fn offers_are_only_things_that_change_the_text() {
        assert_eq!(offers("hello"), vec![SentenceCase, TitleCase, Upper]);
        let o = offers(r#"{"a": 1}"#);
        assert_eq!(o[0], JsonPretty);
        for text in ["", "   \n ", "a\tb\n1\t2", "**x** https://a.b/?utm_x=1 me@a.io", "😀 ünï\r\n\r\ncode"] {
            for t in offers(text) {
                assert_ne!(apply(t, text).as_deref(), Some(text), "{t:?} on {text:?}");
            }
        }
        assert!(offers("").is_empty());
    }

    #[test]
    fn previews_are_cut_on_a_character() {
        let p = previews(&"é".repeat(PREVIEW_CHARS + 5));
        assert!(p.iter().all(|o| o.more && o.preview.chars().count() == PREVIEW_CHARS), "{p:?}");
        assert!(!previews("hi there")[0].more);
    }

    #[test]
    fn the_longest_text_the_history_keeps_is_still_quick() {
        let big = "word **bold** https://a.io/?utm_s=1&x=2 [l](u) 12. item\n".repeat(3600);
        assert!(big.len() <= super::super::store::MAX_TEXT_CHARS + 60_000);
        let t = std::time::Instant::now();
        let _ = offers(&big);
        assert!(t.elapsed() < std::time::Duration::from_secs(5), "{:?}", t.elapsed());
    }

    #[test]
    fn names_the_page_uses() {
        assert_eq!(serde_json::to_value(JsonPretty).unwrap(), "jsonPretty");
        assert!(serde_json::from_str::<Transform>("\"rmRf\"").is_err());
        assert_eq!(ALL.iter().collect::<std::collections::HashSet<_>>().len(), ALL.len());
    }
}

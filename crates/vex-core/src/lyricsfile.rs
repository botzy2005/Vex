//! Word-level timing from LRCLIB's `lyricsfile` field.
//!
//! LRCLIB records carry line-level LRC in `syncedLyrics` and, for many tracks, a YAML "Lyricsfile" with real
//! per-word start times:
//!
//! ```yaml
//! version: ...
//! lines:
//!   - text: "Hello world"
//!     start_ms: 13140
//!     end_ms: 14571
//!     words:
//!       - { text: "Hello ", start_ms: 13179 }
//!       - { text: "world", start_ms: 13650 }
//! ```
//!
//! [`merge_word_timing`] keeps the record's `syncedLyrics` exactly as it is (every line stamp, empty break lines,
//! metadata) and only attaches enhanced-LRC word tags (`<mm:ss.mmm>`) to lines whose text matches a Lyricsfile line
//! with trustworthy word timing. The line's `end_ms` becomes the closing tag, so the last word finishes when singing
//! finishes instead of stretching to the next line. Anything that does not check out stays line-level: VEX never
//! invents word timing.

use serde::Deserialize;

/// Larger Lyricsfiles are ignored (a long song is ~30 KB).
pub const LYRICSFILE_MAX_BYTES: usize = 512 * 1024;
/// A Lyricsfile line matches a synced line only if their start times are this close.
pub const LINE_MATCH_MS: u64 = 1000;
/// Word stamps may sit this far before their line's stamp or after its end (same allowance as the UI).
pub const WORD_SLACK_MS: u64 = 500;
/// How many Lyricsfile lines ahead to look for the next match (skips lines one side does not have).
const LOOKAHEAD: usize = 8;

#[derive(Debug, Deserialize)]
struct Lyricsfile {
    #[serde(default)]
    lines: Vec<LfLine>,
}

#[derive(Debug, Deserialize)]
struct LfLine {
    #[serde(default, deserialize_with = "scalar_text")]
    text: Option<String>,
    #[serde(default, deserialize_with = "scalar_number")]
    start_ms: Option<f64>,
    #[serde(default, deserialize_with = "scalar_number")]
    end_ms: Option<f64>,
    #[serde(default)]
    words: Option<Vec<LfWord>>,
}

#[derive(Debug, Deserialize)]
struct LfWord {
    #[serde(default, deserialize_with = "scalar_text")]
    text: Option<String>,
    #[serde(default, deserialize_with = "scalar_number")]
    start_ms: Option<f64>,
}

// YAML types unquoted scalars ("1999", "true"), so text and times are read leniently: one odd field skips its line
// instead of failing the whole file.
fn scalar_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    use serde_norway::Value;
    Ok(match Option::<Value>::deserialize(d)? {
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    })
}

fn scalar_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    use serde_norway::Value;
    Ok(match Option::<Value>::deserialize(d)? {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse().ok(),
        _ => None,
    })
}

/// A Lyricsfile line whose word timing passed every check.
#[derive(Debug, Clone, PartialEq)]
pub struct TimedLine {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    /// (start_ms, text) per word; the texts concatenate to `text`.
    pub words: Vec<(u64, String)>,
}

fn ms(v: Option<f64>) -> Option<u64> {
    v.filter(|x| x.is_finite() && *x >= 0.0 && *x < 24.0 * 3600.0 * 1000.0).map(|x| x.round() as u64)
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lines of a Lyricsfile that carry trustworthy word timing: every word has a start time, the stamps never go
/// backwards, they stay inside the line (with [`WORD_SLACK_MS`]), and the words spell the line exactly. Returns an
/// empty list for malformed or oversized input.
pub fn timed_lines(yaml: &str) -> Vec<TimedLine> {
    if yaml.len() > LYRICSFILE_MAX_BYTES {
        return Vec::new();
    }
    let Ok(file) = serde_norway::from_str::<Lyricsfile>(yaml) else { return Vec::new() };
    let mut out = Vec::new();
    for line in file.lines {
        let (Some(text), Some(start)) = (line.text.as_deref(), ms(line.start_ms)) else { continue };
        let text = text.trim();
        if text.is_empty() || text.contains(['\n', '\r']) {
            continue;
        }
        let end = ms(line.end_ms).filter(|e| *e > start);
        let Some(words) = line.words.filter(|w| !w.is_empty()) else { continue };
        let mut timed = Vec::with_capacity(words.len());
        let mut last = 0u64;
        let mut ok = true;
        for w in &words {
            let (Some(t), Some(s)) = (w.text.as_deref(), ms(w.start_ms)) else {
                ok = false;
                break;
            };
            // a stray tag-like sequence inside a word would be read as a timestamp by the LRC parser
            if t.contains(['\n', '\r']) || t.contains('<') && t.contains('>') || s < last {
                ok = false;
                break;
            }
            last = s;
            timed.push((s, t.to_string()));
        }
        if !ok {
            continue;
        }
        let joined: String = timed.iter().map(|(_, t)| t.as_str()).collect();
        if joined.trim() != text {
            continue;
        }
        let first = timed[0].0;
        if first + WORD_SLACK_MS < start || end.is_some_and(|e| last > e + WORD_SLACK_MS) {
            continue;
        }
        out.push(TimedLine { text: text.to_string(), start_ms: start, end_ms: end, words: timed });
    }
    out
}

/// `mm:ss.mmm` (minutes may exceed 99).
pub fn stamp(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, (ms / 1000) % 60, ms % 1000)
}

/// The single leading `[mm:ss.xx]` stamp of an LRC line and the text after it. Lines with several stamps (repeated
/// choruses), metadata and anything else return None and are kept verbatim.
fn single_stamp(line: &str) -> Option<(u64, &str)> {
    let rest = line.trim_start().strip_prefix('[')?;
    let close = rest.find(']')?;
    let at = parse_stamp(&rest[..close])?;
    let body = &rest[close + 1..];
    if body.trim_start().starts_with('[') {
        return None;
    }
    Some((at, body))
}

fn parse_stamp(tag: &str) -> Option<u64> {
    let (min, sec) = tag.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (whole, frac) = sec.split_once(['.', ':']).unwrap_or((sec, ""));
    if whole.len() != 2 || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) || frac.len() > 3 {
        return None;
    }
    let s: u64 = whole.parse().ok()?;
    let f: u64 = if frac.is_empty() { 0 } else { format!("{frac:0<3}").parse().ok()? };
    Some((min * 60 + s) * 1000 + f)
}

pub(crate) fn has_nonzero_offset(lrc: &str) -> bool {
    lrc.lines().any(|l| {
        let t = l.trim();
        // `get` keeps this safe on lines that start with multi-byte characters
        t.get(..8).is_some_and(|head| head.eq_ignore_ascii_case("[offset:"))
            && t[8..].trim_end_matches(']').trim().trim_start_matches('+').parse::<i64>() != Ok(0)
    })
}

/// When a Lyricsfile line has no `end_ms`, it is taken to last until the next one starts, but at most this long after
/// its last word starts.
const OPEN_END_MS: u64 = 3000;

fn word_line(at: u64, t: &TimedLine) -> String {
    let mut out = String::new();
    out.push('[');
    out.push_str(&stamp(at));
    out.push(']');
    for (s, w) in &t.words {
        out.push('<');
        out.push_str(&stamp(*s));
        out.push('>');
        out.push_str(w);
    }
    if let Some(e) = t.end_ms.filter(|e| *e > t.words.last().map_or(0, |w| w.0)) {
        out.push('<');
        out.push_str(&stamp(e));
        out.push('>');
    }
    out
}

fn overlap(a: (u64, u64), b: (u64, u64)) -> u64 {
    a.1.min(b.1).saturating_sub(a.0.max(b.0))
}

fn is_break(body: &str) -> bool {
    body.trim().chars().all(|c| c.is_whitespace() || matches!(c, '♪' | '♫' | '♬' | '♩'))
}

/// Line-level `synced` LRC with word timing from the Lyricsfile.
///
/// 1. Lines whose text matches a word-timed Lyricsfile line (same text, start within [`LINE_MATCH_MS`], in order) keep
///    their own stamp and gain word tags.
/// 2. LRCLIB often splits or words the two lists differently (one Lyricsfile line for two synced lines, a word spelled
///    another way). For those stretches the word-timed Lyricsfile line is used instead of the synced lines it covers:
///    real text and real timestamps from the same record. A Lyricsfile line is used only when unmatched synced lines
///    cover at least half of its duration, so nothing is invented or shown twice; the synced lines it replaces are
///    dropped, along with break lines well inside it.
/// 3. Everything else (break lines between lines, metadata, lines without word timing) stays exactly as it was.
///
/// Returns None when no line gained word timing, so callers keep `synced` as it is.
pub fn merge_word_timing(synced: &str, lyricsfile: &str) -> Option<String> {
    // An [offset:] tag shifts the synced stamps (and any word tags) in the UI, while Lyricsfile times are absolute:
    // the two clocks would disagree, so such lyrics stay line-level.
    if has_nonzero_offset(synced) {
        return None;
    }
    let timed = timed_lines(lyricsfile);
    if timed.is_empty() {
        return None;
    }

    struct Row<'a> {
        raw: &'a str,
        at: Option<u64>, // single leading stamp
        body: &'a str,
        matched: Option<usize>,
        keep: bool,
    }
    let mut rows: Vec<Row> = synced
        .lines()
        .map(|raw| match single_stamp(raw) {
            Some((at, body)) => Row { raw, at: Some(at), body, matched: None, keep: true },
            None => Row { raw, at: None, body: "", matched: None, keep: true },
        })
        .collect();

    // 1. exact matches, in order
    let mut next = 0usize;
    for r in rows.iter_mut() {
        let Some(at) = r.at else { continue };
        let want = collapse(r.body);
        if want.is_empty() || r.body.contains('<') {
            continue;
        }
        let end = (next + LOOKAHEAD).min(timed.len());
        if let Some(k) = (next..end).find(|&k| collapse(&timed[k].text) == want && timed[k].start_ms.abs_diff(at) <= LINE_MATCH_MS) {
            r.matched = Some(k);
            next = k + 1;
        }
    }
    let used: std::collections::HashSet<usize> = rows.iter().filter_map(|r| r.matched).collect();

    // Spans of the synced lines: from their stamp to the next stamped line.
    let stamped: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.at.is_some()).map(|(i, _)| i).collect();
    let mut spans = vec![(0u64, 0u64); rows.len()];
    for (p, &i) in stamped.iter().enumerate() {
        let at = rows[i].at.unwrap_or(0);
        let end = stamped.get(p + 1).and_then(|&j| rows[j].at).unwrap_or(at + OPEN_END_MS).max(at);
        spans[i] = (at, end);
    }
    let open_sung: Vec<usize> =
        stamped.iter().copied().filter(|&i| rows[i].matched.is_none() && !is_break(rows[i].body) && !rows[i].body.contains('<')).collect();
    let matched_at: Vec<u64> = rows.iter().filter(|r| r.matched.is_some()).filter_map(|r| r.at).collect();

    // 2. word-timed Lyricsfile lines that stand in for unmatched synced lines
    let mut inserted: Vec<(u64, usize)> = Vec::new(); // (start, timed index)
    for (k, t) in timed.iter().enumerate() {
        if used.contains(&k) {
            continue;
        }
        let last_word = t.words.last().map_or(t.start_ms, |w| w.0);
        let next_start = timed.get(k + 1).map(|n| n.start_ms);
        let end = match t.end_ms {
            Some(e) => e,
            None => next_start.unwrap_or(u64::MAX).min(last_word + OPEN_END_MS),
        };
        let span = (t.start_ms, end.max(t.start_ms + 1));
        // never cut into a line that already has its own word timing (the two lists' stamps may differ by up to
        // LINE_MATCH_MS, so a matched line starting just before this one ends is not a conflict)
        if matched_at.iter().any(|&m| m > span.0 && m + LINE_MATCH_MS < span.1) {
            continue;
        }
        let covered: u64 = open_sung.iter().map(|&i| overlap(span, spans[i])).sum();
        if covered * 2 < span.1 - span.0 {
            continue;
        }
        for &i in &open_sung {
            let at = rows[i].at.unwrap_or(0);
            let s = spans[i];
            if (at + LINE_MATCH_MS >= span.0 && at < span.1) || overlap(span, s) * 2 >= s.1 - s.0 {
                rows[i].keep = false;
            }
        }
        for r in rows.iter_mut() {
            if let Some(at) = r.at {
                // a break near the end marks where the line finishes (the lists differ by up to LINE_MATCH_MS): keep it
                if r.matched.is_none() && is_break(r.body) && at > span.0 && at + LINE_MATCH_MS < span.1 {
                    r.keep = false;
                }
            }
        }
        inserted.push((t.start_ms, k));
    }

    if used.is_empty() && inserted.is_empty() {
        return None;
    }

    // 3. assemble: unstamped lines (metadata, multi-stamp lines) keep their place before the timed lines they precede
    let mut header = String::new();
    let mut timeline: Vec<(u64, usize, String)> = Vec::new(); // (time, order, line)
    let mut order = 0usize;
    for r in &rows {
        if !r.keep {
            continue;
        }
        let line = match (r.at, r.matched) {
            (Some(at), Some(k)) => word_line(at, &timed[k]),
            _ => r.raw.to_string(),
        };
        match r.at {
            Some(at) => timeline.push((at, order, line)),
            None if timeline.is_empty() => {
                header.push_str(&line);
                header.push('\n');
            }
            None => {
                let t = timeline.last().map_or(0, |l| l.0);
                timeline.push((t, order, line));
            }
        }
        order += 1;
    }
    for (start, k) in &inserted {
        timeline.push((*start, order, word_line(*start, &timed[*k])));
        order += 1;
    }
    timeline.sort_by_key(|(t, o, _)| (*t, *o));
    let mut out = header;
    for (_, _, line) in timeline {
        out.push_str(&line);
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
version: '1.0'
metadata:
  title: Song
  duration_ms: 200000
lines:
  - text: Hello world
    start_ms: 13140
    end_ms: 14571
    words:
      - text: 'Hello '
        start_ms: 13179
      - text: world
        start_ms: 13650
  - text: Second line here
    start_ms: 15000
    end_ms: 17000
    words:
      - { text: 'Second ', start_ms: 15000 }
      - { text: 'line ', start_ms: 15500 }
      - { text: here, start_ms: 16100 }
plain: x
"#;

    const SYNCED: &str = "[ar:Band]\n[00:13.14] Hello world\n[00:15.00] Second line here\n[00:17.50]\n[00:20.00] No words here\n";

    #[test]
    fn reads_word_timing() {
        let t = timed_lines(FILE);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].text, "Hello world");
        assert_eq!(t[0].start_ms, 13140);
        assert_eq!(t[0].end_ms, Some(14571));
        assert_eq!(t[0].words, vec![(13179, "Hello ".to_string()), (13650, "world".to_string())]);
    }

    #[test]
    fn merges_words_and_keeps_every_line_stamp() {
        let m = merge_word_timing(SYNCED, FILE).unwrap();
        let lines: Vec<&str> = m.lines().collect();
        assert_eq!(lines[0], "[ar:Band]");
        assert_eq!(lines[1], "[00:13.140]<00:13.179>Hello <00:13.650>world<00:14.571>");
        assert_eq!(lines[2], "[00:15.000]<00:15.000>Second <00:15.500>line <00:16.100>here<00:17.000>");
        assert_eq!(lines[3], "[00:17.50]", "empty break lines are kept as they are");
        assert_eq!(lines[4], "[00:20.00] No words here", "unmatched lines stay line-level");
        assert_eq!(lines.len(), 5);
        // the line stamps are unchanged: the same set of times as the original
        assert_eq!(crate::lyrics::last_line_ms(&m), crate::lyrics::last_line_ms(SYNCED));
    }

    #[test]
    fn nothing_to_merge_returns_none() {
        assert_eq!(merge_word_timing(SYNCED, "lines: []"), None);
        assert_eq!(merge_word_timing(SYNCED, "not: [valid"), None);
        assert_eq!(merge_word_timing(SYNCED, ""), None);
        assert_eq!(merge_word_timing("[00:01.00] Other text", FILE), None, "no line matches");
        let huge = format!("lines: []\n#{}", "x".repeat(LYRICSFILE_MAX_BYTES));
        assert!(timed_lines(&huge).is_empty());
    }

    #[test]
    fn untrustworthy_words_are_dropped() {
        let bad = |words: &str, extra: &str| format!("lines:\n  - text: Hello world\n    start_ms: 13140\n{extra}    words: {words}\n");
        // backwards
        assert!(timed_lines(&bad("[{text: 'Hello ', start_ms: 13700}, {text: world, start_ms: 13650}]", "")).is_empty());
        // words do not spell the line
        assert!(timed_lines(&bad("[{text: 'Hello ', start_ms: 13179}, {text: there, start_ms: 13650}]", "")).is_empty());
        // a word without a time
        assert!(timed_lines(&bad("[{text: 'Hello '}, {text: world, start_ms: 13650}]", "")).is_empty());
        // first word long before the line
        assert!(timed_lines(&bad("[{text: 'Hello ', start_ms: 10000}, {text: world, start_ms: 13650}]", "")).is_empty());
        // last word long after the line ends
        assert!(timed_lines(&bad("[{text: 'Hello ', start_ms: 13179}, {text: world, start_ms: 16000}]", "    end_ms: 14571\n")).is_empty());
        // negative or non-numeric times
        assert!(timed_lines(&bad("[{text: 'Hello ', start_ms: -5}, {text: world, start_ms: 13650}]", "")).is_empty());
        assert!(timed_lines(&bad("[{text: 'Hello ', start_ms: soon}, {text: world, start_ms: 13650}]", "")).is_empty());
        // a word that looks like an LRC word tag
        assert!(timed_lines("lines:\n  - text: a<01:00.00>b\n    start_ms: 1000\n    words: [{text: a<01:00.00>b, start_ms: 1000}]\n").is_empty());
        // a good line next to bad ones survives
        assert_eq!(timed_lines(&bad("[{text: 'Hello ', start_ms: 13179}, {text: world, start_ms: 13650}]", "")).len(), 1);
    }

    #[test]
    fn lines_without_word_arrays_are_line_level() {
        let f = "lines:\n  - text: Hello world\n    start_ms: 13140\n    end_ms: 14571\n";
        assert!(timed_lines(f).is_empty());
        assert_eq!(merge_word_timing(SYNCED, f), None);
    }

    #[test]
    fn matching_is_by_text_and_nearby_time_in_order() {
        // same text sung twice: each synced line takes the Lyricsfile line closest in order and time
        let f = "lines:\n  - {text: La la, start_ms: 1000, words: [{text: 'La ', start_ms: 1000}, {text: la, start_ms: 1400}]}\n  - {text: La la, start_ms: 9000, words: [{text: 'La ', start_ms: 9000}, {text: la, start_ms: 9300}]}\n";
        let m = merge_word_timing("[00:01.00]La la\n[00:09.00]La la\n", f).unwrap();
        assert_eq!(m, "[00:01.000]<00:01.000>La <00:01.400>la\n[00:09.000]<00:09.000>La <00:09.300>la\n");
        // too far apart in time: no match
        assert_eq!(merge_word_timing("[00:05.00]La la\n", "lines:\n  - {text: La la, start_ms: 9000, words: [{text: 'La ', start_ms: 9000}, {text: la, start_ms: 9300}]}\n"), None);
        // whitespace differences between the two sources do not matter; the Lyricsfile's spelling is used
        let m = merge_word_timing("[00:01.00]  La   la ", "lines:\n  - {text: La la, start_ms: 1000, words: [{text: 'La ', start_ms: 1000}, {text: la, start_ms: 1400}]}\n").unwrap();
        assert_eq!(m, "[00:01.000]<00:01.000>La <00:01.400>la\n");
    }

    #[test]
    fn repeated_stamp_lines_and_existing_word_tags_are_kept_verbatim() {
        let f = "lines:\n  - {text: Hey, start_ms: 1000, words: [{text: Hey, start_ms: 1000}]}\n";
        assert_eq!(merge_word_timing("[00:01.00][00:30.00]Hey\n", f), None);
        assert_eq!(merge_word_timing("[00:01.00]<00:01.00>Hey\n", f), None);
    }

    #[test]
    fn non_string_yaml_scalars_are_handled() {
        // YAML would read these as numbers/booleans; they must still work as text or be skipped, never panic
        let f = "lines:\n  - {text: '1999', start_ms: 1000, words: [{text: '1999', start_ms: 1000}]}\n  - {text: 2000, start_ms: 2000, words: [{text: 2000, start_ms: 2000}]}\n";
        let t = timed_lines(f);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].text.as_str(), t[1].text.as_str()), ("1999", "2000"));
        // an unparseable time skips that line only
        let f = "lines:\n  - {text: A, start_ms: [1], words: [{text: A, start_ms: 1}]}\n  - {text: B, start_ms: 5, words: [{text: B, start_ms: 5}]}\n";
        assert_eq!(timed_lines(f).len(), 1);
    }

    #[test]
    fn lrclib_stored_shape_with_centisecond_synced_stamps() {
        // LRCLIB derives syncedLyrics from a stored Lyricsfile, rounding stamps to centiseconds (12492 -> [00:12.49]).
        let f = "metadata:\n  title: T\n  artist: A\n  instrumental: false\nlines:\n  - text: Hello world\n    start_ms: 12492\n    words:\n      - text: \"Hello \"\n        start_ms: 12492\n      - text: world\n        start_ms: 12990\nplain: |\n  Hello world\n";
        let m = merge_word_timing("[00:12.49]Hello world", f).unwrap();
        assert_eq!(m, "[00:12.490]<00:12.492>Hello <00:12.990>world\n", "line stamp kept, words attached");
        // LRCLIB also flags word sync when the words carry no times; such lines stay line-level
        let untimed = "lines:\n  - text: Hello world\n    start_ms: 12492\n    words:\n      - text: \"Hello \"\n      - text: world\n";
        assert_eq!(merge_word_timing("[00:12.49]Hello world", untimed), None);
    }

    #[test]
    fn an_offset_tag_keeps_the_lyrics_line_level() {
        let with = format!("[offset:+300]\n{SYNCED}");
        assert_eq!(merge_word_timing(&with, FILE), None);
        let odd = format!("[Offset: x]\n{SYNCED}");
        assert_eq!(merge_word_timing(&odd, FILE), None, "an unreadable offset is treated as an offset");
        // lines starting with multi-byte text never trip the check (or panic)
        assert!(!has_nonzero_offset("[夜空に輝く]\n[ofs€t:1]\n[00:01.00]é"));
        let zero = format!("[offset:0]\n{SYNCED}");
        assert!(merge_word_timing(&zero, FILE).is_some());
    }

    // ---- real LRCLIB records (lyric letters replaced by x; structure and every timestamp unchanged)

    fn real(json: &str) -> (String, String) {
        let c: crate::lyrics::Candidate = serde_json::from_str(json).unwrap();
        assert!(c.word_synced());
        (c.synced_lyrics.unwrap(), c.lyricsfile.unwrap())
    }

    const LOSER: &str = include_str!("../../../tests/fixtures/lrclib-24154067-masked.json");
    const LOSER_MERGED: &str = include_str!("../../../tests/fixtures/lrclib-24154067-merged.lrc");
    const WDTA: &str = include_str!("../../../tests/fixtures/lrclib-7841485-excerpt-masked.json");
    const WDTA_MERGED: &str = include_str!("../../../tests/fixtures/lrclib-7841485-excerpt-merged.lrc");

    #[test]
    fn real_record_every_word_timed_line_gets_its_words() {
        // LRCLIB 24154067: 29 word-timed lines. Three of them are worded differently in syncedLyrics, which exact
        // matching left line-level; they now use the Lyricsfile line.
        let (synced, file) = real(LOSER);
        let m = merge_word_timing(&synced, &file).unwrap();
        assert_eq!(m, LOSER_MERGED, "the frontend tests parse this file");
        let tagged = m.lines().filter(|l| l.contains('<')).count();
        assert_eq!(tagged, 29);
        assert_eq!(timed_lines(&file).len(), 29);
        // what stays line-level: break markers and the last line, which has no word timing in the Lyricsfile
        let plain: Vec<&str> = m.lines().filter(|l| !l.contains('<') && !is_break(single_stamp(l).map_or("", |s| s.1))).collect();
        assert_eq!(plain, vec!["[03:28.89] Xxxx"]);
        // exactly matched lines keep their synced stamp; replaced ones move by at most LINE_MATCH_MS
        let before: Vec<(u64, String)> = synced.lines().filter_map(single_stamp).map(|(t, b)| (t, collapse(b))).collect();
        for line in m.lines() {
            let Some((at, _)) = single_stamp(line) else { continue };
            assert!(before.iter().any(|(t, _)| t.abs_diff(at) <= LINE_MATCH_MS), "{line}");
        }
        let kept = m.lines().filter_map(single_stamp).filter(|(t, _)| before.iter().any(|(b, _)| b == t)).count();
        assert_eq!(kept, m.lines().count() - 3, "only the three reworded lines change their stamp");
    }

    #[test]
    fn real_record_with_differently_split_lines_is_word_timed_throughout() {
        // LRCLIB 7841485 (first 20 s): the Lyricsfile joins pairs of synced lines, so no line matches exactly.
        let (synced, file) = real(WDTA);
        let m = merge_word_timing(&synced, &file).unwrap();
        assert_eq!(m, WDTA_MERGED);
        let starts: Vec<u64> = m.lines().filter_map(single_stamp).map(|(t, _)| t).collect();
        assert_eq!(starts, vec![420, 5290, 10160, 14120, 19630]);
        assert!(m.lines().all(|l| l.contains('<')));
    }

    #[test]
    fn real_record_with_split_words_and_trailing_spaces() {
        // LRCLIB 1001685 (first five word-timed lines): words carry their own end_ms, one word is split in two
        // ("xxxxx" + "xxx "), and every line ends with a space. All five lines get their word timing.
        let (synced, file) = real(include_str!("../../../tests/fixtures/lrclib-1001685-masked.json"));
        let m = merge_word_timing(&synced, &file).unwrap();
        let tagged: Vec<u64> = m.lines().filter(|l| l.contains('<')).filter_map(single_stamp).map(|(t, _)| t).collect();
        assert_eq!(tagged, vec![30_720, 37_990, 44_210, 51_440, 58_690]);
        assert!(m.starts_with("[00:30.720]<00:30.728>X <00:30.995>xx <00:31.355>xxx <00:32.237>xxx <00:32.571>xxxx <00:33.522>xxxxx<00:34.158>xxx <00:35.115>\n"));
    }

    /// Word stamps of a merged line, its stamp, and the next line's stamp (its slot end).
    fn word_slots(merged: &str) -> Vec<(u64, Vec<u64>, Option<u64>)> {
        let stamps: Vec<(u64, &str)> = merged.lines().filter_map(single_stamp).collect();
        stamps
            .iter()
            .enumerate()
            .filter(|(_, (_, body))| body.contains('<'))
            .map(|(i, (at, body))| {
                let words = body.split('<').skip(1).filter_map(|t| single_stamp(&format!("[{}]", t.split('>').next()?)).map(|s| s.0)).collect();
                (*at, words, stamps.get(i + 1).map(|s| s.0))
            })
            .collect()
    }

    #[test]
    fn real_record_whose_two_lists_disagree_by_up_to_a_second_keeps_every_word_timed_line() {
        // LRCLIB 34325089 (The One That Got Away). 48 lines match their synced line exactly, but LRCLIB's word stamps
        // start up to 1000 ms before the synced stamp on 26 of them. The merge keeps them all; the UI used to drop
        // those 26 (it only allowed 500 ms), so on the laptop only 29 of 55 lines swept and glowed.
        let (synced, file) = real(include_str!("../../../tests/fixtures/lrclib-34325089-masked.json"));
        let m = merge_word_timing(&synced, &file).unwrap();
        assert_eq!(m, include_str!("../../../tests/fixtures/lrclib-34325089-merged.lrc"), "the frontend tests parse this file");
        assert_eq!(timed_lines(&file).len(), 55);
        let slots = word_slots(&m);
        assert_eq!(slots.len(), 55);
        let early = slots.iter().filter(|(at, w, _)| w[0] + WORD_SLACK_MS < *at).count();
        assert_eq!(early, 26, "word timing that starts more than 500 ms before its synced stamp");
    }

    #[test]
    fn merged_word_stamps_stay_within_the_slack_the_ui_accepts() {
        // The contract with the UI (src/lyrics/sync.ts WORD_SLOT_SLACK_MS): word stamps of a merged line sit at most
        // LINE_MATCH_MS before its stamp or after its slot, and the UI accepts at least that much.
        let ui = include_str!("../../../src/lyrics/sync.ts");
        let ui_slack: u64 = ui
            .lines()
            .find_map(|l| l.trim().strip_prefix("export const WORD_SLOT_SLACK_MS = ")?.trim_end_matches(';').parse().ok())
            .expect("WORD_SLOT_SLACK_MS in sync.ts");
        assert!(ui_slack >= LINE_MATCH_MS, "the UI would discard word timing the merge attaches");
        for json in [LOSER, WDTA, include_str!("../../../tests/fixtures/lrclib-34325089-masked.json"), include_str!("../../../tests/fixtures/lrclib-1001685-masked.json")] {
            let (synced, file) = real(json);
            let m = merge_word_timing(&synced, &file).unwrap();
            for (at, words, next) in word_slots(&m) {
                assert!(words[0] + LINE_MATCH_MS >= at, "first word {} vs line {at}", words[0]);
                // merged lines end with a closing tag, so the last word is the stamp before it
                let last_word = words[words.len().saturating_sub(2)];
                if let Some(n) = next {
                    assert!(last_word <= n.max(at) + LINE_MATCH_MS, "last word {last_word} vs slot end {n}");
                }
            }
        }
    }

    #[test]
    fn a_lyricsfile_line_is_used_only_where_unmatched_synced_lines_cover_it() {
        let f = |extra: &str| format!("lines:\n  - {{text: A b c, start_ms: 10000, end_ms: 14000, words: [{{text: 'A ', start_ms: 10000}}, {{text: 'b ', start_ms: 11000}}, {{text: c, start_ms: 12000}}]}}\n{extra}");
        // two synced lines covering the same stretch, worded differently: replaced by the one word-timed line
        let m = merge_word_timing("[00:09.80]A b\n[00:11.90]see\n[00:14.00]\n", &f("")).unwrap();
        assert_eq!(m, "[00:10.000]<00:10.000>A <00:11.000>b <00:12.000>c<00:14.000>\n[00:14.00]\n");
        // a synced line elsewhere in time is not touched, and nothing is inserted where synced has no line
        assert_eq!(merge_word_timing("[00:30.00]Other\n", &f("")), None);
        // a synced break deep inside the replaced stretch goes; one at its very end stays
        let m = merge_word_timing("[00:10.00]A b\n[00:11.90]see\n[00:12.50]\n[00:13.50]♪\n", &f("")).unwrap();
        assert_eq!(m, "[00:10.000]<00:10.000>A <00:11.000>b <00:12.000>c<00:14.000>\n[00:13.50]♪\n");
        // but where synced says the singing stopped early (a break right after a short line), stay line-level
        assert_eq!(merge_word_timing("[00:10.00]A b\n[00:11.00]\n", &f("")), None);
        // never cut into a line that already has its own word timing
        let two = f("  - {text: X y, start_ms: 12000, end_ms: 13000, words: [{text: 'X ', start_ms: 12000}, {text: y, start_ms: 12500}]}\n");
        let m = merge_word_timing("[00:10.00]Q\n[00:12.00]X y\n", &two.replace("end_ms: 14000", "end_ms: 16000")).unwrap();
        assert_eq!(m, "[00:10.00]Q\n[00:12.000]<00:12.000>X <00:12.500>y<00:13.000>\n");
    }

    #[test]
    fn stamps_format_with_millisecond_precision() {
        assert_eq!(stamp(0), "00:00.000");
        assert_eq!(stamp(13_179), "00:13.179");
        assert_eq!(stamp(6_000_001), "100:00.001");
    }
}

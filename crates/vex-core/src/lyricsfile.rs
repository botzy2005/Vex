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

/// Line-level `synced` LRC with word tags added from the Lyricsfile wherever a line matches (same text, start within
/// [`LINE_MATCH_MS`], in order). Every line stamp of `synced` is kept unchanged. Returns None when no line gained
/// word timing, so callers keep `synced` as it is.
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
    let mut next = 0usize; // first Lyricsfile line not yet used
    let mut merged = 0usize;
    let mut out = String::with_capacity(synced.len() * 2);
    for raw in synced.lines() {
        let mut emitted = false;
        if let Some((at, body)) = single_stamp(raw) {
            let want = collapse(body);
            // the body must be plain line-level text (no existing word tags)
            if !want.is_empty() && !body.contains('<') {
                let end = (next + LOOKAHEAD).min(timed.len());
                if let Some(k) = (next..end).find(|&k| collapse(&timed[k].text) == want && timed[k].start_ms.abs_diff(at) <= LINE_MATCH_MS) {
                    let t = &timed[k];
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
                    next = k + 1;
                    merged += 1;
                    emitted = true;
                }
            }
        }
        if !emitted {
            out.push_str(raw);
        }
        out.push('\n');
    }
    (merged > 0).then_some(out)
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

    #[test]
    fn stamps_format_with_millisecond_precision() {
        assert_eq!(stamp(0), "00:00.000");
        assert_eq!(stamp(13_179), "00:13.179");
        assert_eq!(stamp(6_000_001), "100:00.001");
    }
}

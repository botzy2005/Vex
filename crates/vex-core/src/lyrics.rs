//! Automatic synced-lyrics lookup against LRCLIB (https://lrclib.net).
//!
//! All decision logic is pure and testable: title/artist cleaning, URL
//! building, candidate scoring by duration and name, and a positive/negative
//! cache. The only I/O is behind the [`HttpGet`] trait, implemented with a
//! real HTTP client in the Tauri shell and with fakes in tests.
//!
//! Nothing is stored in the repository; lyrics are fetched on demand, kept in
//! memory for the session, and never written to disk.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const LRCLIB_BASE: &str = "https://lrclib.net/api";

/// What the media session told us about the playing track.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackQuery {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
}

/// One LRCLIB record (fields we use).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    /// LRCLIB's record id (reported to the UI for diagnostics).
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub track_name: String,
    #[serde(default)]
    pub artist_name: String,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
    /// LRCLIB marks records whose Lyricsfile has word-level timing. Read leniently: an unexpected value counts as
    /// "no", never as a broken record.
    #[serde(default, deserialize_with = "lenient_true")]
    pub has_word_sync: bool,
    /// Raw Lyricsfile YAML (see [`crate::lyricsfile`]), when the record has one.
    #[serde(default, deserialize_with = "lenient_string")]
    pub lyricsfile: Option<String>,
}

fn lenient_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(matches!(serde_json::Value::deserialize(d)?, serde_json::Value::Bool(true)))
}

fn lenient_string<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) => Some(s),
        _ => None,
    })
}

impl Candidate {
    /// The record says it has word timing and carries the Lyricsfile to read it from.
    pub fn word_synced(&self) -> bool {
        self.has_word_sync && self.lyricsfile.as_deref().is_some_and(|s| !s.trim().is_empty())
    }
}

/// Result handed to the UI. `synced` is raw LRC text; the UI parses it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsResult {
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub instrumental: bool,
    pub source: String,
    /// The LRCLIB record the lyrics came from, for diagnostics (shown in the lyrics footer's tooltip and timing log).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_id: Option<i64>,
}

/// Minimal HTTP surface. `Ok(None)` means 404 (a definite "no such record").
pub trait HttpGet {
    fn get(&self, url: &str) -> Result<Option<String>, String>;
}

// ---------------------------------------------------------------- cleaning

const NOISE_WORDS: &[&str] = &[
    "official video",
    "official music video",
    "official audio",
    "official lyric video",
    "lyric video",
    "lyrics",
    "audio",
    "video",
    "hd",
    "hq",
    "4k",
    "remastered",
    "remaster",
    "live",
    "visualizer",
    "explicit",
    "clean",
    "mv",
    "m/v",
];

/// True if a bracketed group is metadata rather than part of the song name.
fn is_noise_group(inner: &str) -> bool {
    let l = inner.to_lowercase();
    if l.starts_with("feat") || l.starts_with("ft.") || l.starts_with("ft ") || l.starts_with("with ") {
        return true;
    }
    if l.contains("remaster") || l.contains("version") && l.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    NOISE_WORDS.iter().any(|n| l == *n || l.contains(n))
}

/// Remove `(…)`/`[…]` groups that are metadata, and trailing " - Remastered 2011" style suffixes.
pub fn clean_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let chars: Vec<char> = title.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        let close = match open {
            '(' => Some(')'),
            '[' => Some(']'),
            _ => None,
        };
        if let Some(close) = close {
            if let Some(rel) = chars[i + 1..].iter().position(|c| *c == close) {
                let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                if is_noise_group(&inner) {
                    i += rel + 2;
                    continue;
                }
            }
        }
        out.push(open);
        i += 1;
    }
    // " - Remastered 2011", " - Live", " - Radio Edit"
    if let Some(pos) = out.rfind(" - ") {
        let tail = out[pos + 3..].to_lowercase();
        let tail_noise = tail.contains("remaster")
            || tail.starts_with("live")
            || tail.contains("radio edit")
            || tail.contains("single version")
            || tail.contains("album version")
            || tail.contains("mono")
            || tail.contains("stereo");
        if tail_noise {
            out.truncate(pos);
        }
    }
    collapse_spaces(&out)
}

/// "Artist - Topic" (YouTube auto channels) → "Artist".
pub fn clean_artist(artist: &str) -> String {
    let a = artist.trim();
    let a = a.strip_suffix(" - Topic").unwrap_or(a);
    let a = a.strip_suffix("VEVO").map(str::trim_end).unwrap_or(a);
    collapse_spaces(a)
}

/// First credited artist: "A, B", "A & B", "A feat. B", "A x B" → "A".
pub fn primary_artist(artist: &str) -> String {
    let a = clean_artist(artist);
    let lower = a.to_lowercase();
    let mut cut = a.len();
    for sep in [", ", " & ", " feat. ", " feat ", " ft. ", " featuring ", " x ", " × ", " and ", " with "] {
        if let Some(p) = lower.find(sep) {
            cut = cut.min(p);
        }
    }
    a[..cut].trim().to_string()
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lower-case, strip punctuation: used for fuzzy equality.
pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------- URLs

pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn get_url(title: &str, artist: &str, album: Option<&str>, duration_secs: Option<u64>) -> String {
    let mut u = format!(
        "{LRCLIB_BASE}/get?track_name={}&artist_name={}",
        percent_encode(title),
        percent_encode(artist)
    );
    if let Some(a) = album.filter(|a| !a.trim().is_empty()) {
        u.push_str(&format!("&album_name={}", percent_encode(a)));
    }
    if let Some(d) = duration_secs {
        u.push_str(&format!("&duration={d}"));
    }
    u
}

pub fn search_url(title: &str, artist: &str) -> String {
    format!(
        "{LRCLIB_BASE}/search?track_name={}&artist_name={}",
        percent_encode(title),
        percent_encode(artist)
    )
}

// ---------------------------------------------------------------- selection

/// Max difference between the player's duration and a record's duration.
pub const DURATION_TOLERANCE_SECS: f64 = 4.0;

/// How far a synced record's last line may sit past the end of the playing track. A record whose lyrics run
/// longer than the track belongs to a longer recording (extended or live version) and is out of time with it.
pub const LAST_LINE_SLACK_MS: u64 = 3000;

/// Latest `[mm:ss.xx]` line stamp in LRC text (milliseconds), ignoring metadata tags and `<word>` tags.
pub fn last_line_ms(lrc: &str) -> Option<u64> {
    let mut last: Option<u64> = None;
    for line in lrc.lines() {
        let mut rest = line.trim_start();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(close) = stripped.find(']') else { break };
            let tag = &stripped[..close];
            if let Some(ms) = parse_stamp(tag) {
                last = Some(last.map_or(ms, |l| l.max(ms)));
            }
            rest = &stripped[close + 1..];
        }
    }
    last
}

fn parse_stamp(tag: &str) -> Option<u64> {
    let (min, sec) = tag.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (whole, frac) = match sec.split_once(['.', ':']) {
        Some((w, f)) => (w, f),
        None => (sec, ""),
    };
    if whole.len() != 2 || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) || frac.len() > 3 {
        return None;
    }
    let s: u64 = whole.parse().ok()?;
    let f: u64 = if frac.is_empty() { 0 } else { format!("{frac:0<3}").parse().ok()? };
    Some((min * 60 + s) * 1000 + f)
}

/// Choose the best record with synced lyrics for the playing track, or None.
/// Records whose duration disagrees by more than the tolerance are rejected
/// (they are almost always a different recording with different timing).
/// Word timing breaks ties: among equally good matches a word-synced record wins. When the best match has no word
/// timing, a word-synced record with the same title and artist match is taken instead only if its line stamps show it
/// is the same recording ([`same_recording`]): uploads of one recording often store lengths a few seconds apart
/// (Spotify reports 205 s for a song most uploads list as 208 s), which must not cost real word timing. A different
/// recording is never chosen for having word timing.
pub fn pick_best<'a>(cands: &'a [Candidate], title: &str, artist: &str, duration_ms: Option<u64>) -> Option<&'a Candidate> {
    let want_title = normalize(&clean_title(title));
    let want_artist = normalize(&primary_artist(artist));
    let want_secs = duration_ms.map(|d| d as f64 / 1000.0);

    let mut best: Option<(&Candidate, f64)> = None;
    let mut word_synced: Vec<(&Candidate, f64, f64)> = Vec::new(); // (record, score, title + artist score)
    for c in cands {
        let has_synced = c.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty());
        if !has_synced {
            continue;
        }
        let mut score = 0.0;
        let t = normalize(&clean_title(&c.track_name));
        if t == want_title {
            score += 10.0;
        } else if word_prefix(&t, &want_title) || word_prefix(&want_title, &t) {
            score += 4.0;
        } else {
            continue; // title unrelated
        }
        let a = normalize(&primary_artist(&c.artist_name));
        if a == want_artist {
            score += 6.0;
        } else if word_prefix(&a, &want_artist) || word_prefix(&want_artist, &a) {
            score += 2.0;
        } else if !want_artist.is_empty() {
            continue; // different artist
        }
        let names = score;
        if let (Some(w), Some(d)) = (want_secs, c.duration) {
            let diff = (w - d).abs();
            if diff > DURATION_TOLERANCE_SECS {
                continue;
            }
            score += 4.0 - diff; // closer is better
        }
        if let (Some(want), Some(last)) = (duration_ms, c.synced_lyrics.as_deref().and_then(last_line_ms)) {
            if last > want + LAST_LINE_SLACK_MS {
                continue; // lyrics run past the end of this recording
            }
        }
        if c.word_synced() {
            word_synced.push((c, score, names));
        }
        let better = match best {
            None => true,
            Some((b, s)) => score > s || (score == s && c.word_synced() && !b.word_synced()),
        };
        if better {
            best = Some((c, score));
        }
    }
    let (b, _) = best?;
    if b.word_synced() {
        return Some(b);
    }
    let b_names = {
        let t = normalize(&clean_title(&b.track_name));
        let a = normalize(&primary_artist(&b.artist_name));
        (if t == want_title { 10.0 } else { 4.0 }) + (if a == want_artist { 6.0 } else if want_artist.is_empty() { 0.0 } else { 2.0 })
    };
    word_synced.sort_by(|x, y| y.1.total_cmp(&x.1));
    let same = word_synced.into_iter().find(|(c, _, names)| *names >= b_names && same_recording(b, c));
    Some(same.map_or(b, |(c, _, _)| c))
}

/// Two uploads time the same recording: at least 80% of the sung lines of `a` have a line in `b` within
/// [`SAME_RECORDING_LINE_MS`], and `b` has about as many sung lines (a different edit or version moves or drops lines).
pub fn same_recording(a: &Candidate, b: &Candidate) -> bool {
    let stamps = |c: &Candidate| -> Vec<u64> {
        c.synced_lyrics
            .as_deref()
            .unwrap_or("")
            .lines()
            .filter_map(|l| {
                let rest = l.trim_start().strip_prefix('[')?;
                let close = rest.find(']')?;
                let body = rest[close + 1..].trim();
                if body.is_empty() || body.chars().all(|ch| matches!(ch, '♪' | '♫' | '♬' | '♩' | ' ')) {
                    return None;
                }
                parse_stamp(&rest[..close])
            })
            .collect()
    };
    let (sa, sb) = (stamps(a), stamps(b));
    if sa.len() < 4 || sb.len() < 4 {
        return false;
    }
    let (lo, hi) = (sa.len().min(sb.len()), sa.len().max(sb.len()));
    if (hi - lo) * 5 > hi {
        return false; // more than 20% of lines differ in number
    }
    let near = sa.iter().filter(|&&t| sb.iter().any(|&u| u.abs_diff(t) <= SAME_RECORDING_LINE_MS)).count();
    near * 5 >= sa.len() * 4
}

/// Line stamps of two uploads of one recording agree within this (uploaders time lines by hand).
pub const SAME_RECORDING_LINE_MS: u64 = 600;

/// `long` starts with `short` followed by a word boundary ("song extended" vs "song").
fn word_prefix(long: &str, short: &str) -> bool {
    !short.is_empty() && long.len() > short.len() && long.starts_with(short) && long.as_bytes()[short.len()] == b' '
}

fn result_from(c: &Candidate) -> LyricsResult {
    let synced = c.synced_lyrics.clone().filter(|s| !s.trim().is_empty());
    // Word timing from the record's Lyricsfile is merged into its line-level lyrics (see lyricsfile::merge_word_timing).
    let synced = match (&synced, c.lyricsfile.as_deref()) {
        (Some(lrc), Some(file)) => crate::lyricsfile::merge_word_timing(lrc, file).or(synced),
        _ => synced,
    };
    LyricsResult {
        synced,
        plain: c.plain_lyrics.clone().filter(|s| !s.trim().is_empty()),
        instrumental: c.instrumental,
        source: "LRCLIB".to_string(),
        record_id: c.id,
    }
}

// ---------------------------------------------------------------- client

#[derive(Debug, Clone)]
enum CacheEntry {
    Hit(LyricsResult),
    /// A definite miss: do not ask again this session.
    Miss,
}

/// Lookup with an in-memory positive/negative cache. Network *errors* are
/// never cached as misses, so a temporary outage does not hide lyrics.
pub struct LyricsClient<H: HttpGet> {
    http: H,
    cache: HashMap<String, CacheEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LookupError {
    Network(String),
}

impl<H: HttpGet> LyricsClient<H> {
    pub fn new(http: H) -> Self {
        Self { http, cache: HashMap::new() }
    }

    fn key(q: &TrackQuery) -> String {
        format!(
            "{}\u{0}{}\u{0}{}",
            normalize(&q.artist),
            normalize(&q.title),
            q.duration_ms.map(|d| d / 1000).unwrap_or(0)
        )
    }

    pub fn lookup(&mut self, q: &TrackQuery) -> Result<Option<LyricsResult>, LookupError> {
        let key = Self::key(q);
        match self.cache.get(&key) {
            Some(CacheEntry::Hit(r)) => return Ok(Some(r.clone())),
            Some(CacheEntry::Miss) => return Ok(None),
            None => {}
        }
        let found = self.lookup_uncached(q)?;
        self.cache.insert(
            key,
            match &found {
                Some(r) => CacheEntry::Hit(r.clone()),
                None => CacheEntry::Miss,
            },
        );
        Ok(found)
    }

    /// Strategy, cheapest and most exact first:
    ///  1. exact `get` with cleaned title, full artist, album and duration
    ///  2. `search` with cleaned title and primary artist, scored by duration
    ///  3. `search` with cleaned title and the raw artist (catches odd credits)
    fn lookup_uncached(&mut self, q: &TrackQuery) -> Result<Option<LyricsResult>, LookupError> {
        let title = clean_title(&q.title);
        if title.is_empty() {
            return Ok(None);
        }
        let artist_full = clean_artist(&q.artist);
        let artist_main = primary_artist(&q.artist);
        let secs = q.duration_ms.map(|d| (d as f64 / 1000.0).round() as u64);

        // 1. exact
        if !artist_full.is_empty() && secs.is_some() {
            let url = get_url(&title, &artist_full, q.album.as_deref(), secs);
            if let Some(body) = self.http.get(&url).map_err(LookupError::Network)? {
                if let Ok(c) = serde_json::from_str::<Candidate>(&body) {
                    if c.instrumental {
                        return Ok(Some(result_from(&c)));
                    }
                    if pick_best(std::slice::from_ref(&c), &q.title, &q.artist, q.duration_ms).is_some() {
                        if !c.word_synced() {
                            // LRCLIB often holds several uploads of the same recording; one of them may have word
                            // timing. Look once, and only take one that matches at least as well as this record.
                            if let Ok(Some(body)) = self.http.get(&search_url(&title, &artist_main)) {
                                if let Ok(mut cands) = serde_json::from_str::<Vec<Candidate>>(&body) {
                                    cands.insert(0, c.clone());
                                    if let Some(best) = pick_best(&cands, &q.title, &q.artist, q.duration_ms) {
                                        return Ok(Some(result_from(best)));
                                    }
                                }
                            }
                        }
                        return Ok(Some(result_from(&c)));
                    }
                }
            }
        }

        // 2 & 3. search
        let mut tried: Vec<String> = Vec::new();
        for artist in [artist_main.as_str(), artist_full.as_str(), q.artist.as_str()] {
            if tried.iter().any(|t| t == artist) {
                continue;
            }
            tried.push(artist.to_string());
            let url = search_url(&title, artist);
            let Some(body) = self.http.get(&url).map_err(LookupError::Network)? else { continue };
            let Ok(cands) = serde_json::from_str::<Vec<Candidate>>(&body) else { continue };
            if let Some(c) = pick_best(&cands, &q.title, &q.artist, q.duration_ms) {
                return Ok(Some(result_from(c)));
            }
        }
        Ok(None)
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[test]
    fn finds_the_last_line_stamp() {
        assert_eq!(last_line_ms("[ar:x]\n[00:01.00]a\n[03:20.5]b\n[00:10.00][02:00.00]c"), Some(200_500));
        assert_eq!(last_line_ms("[00:05.123]<00:05.200>w"), Some(5_123));
        assert_eq!(last_line_ms("no stamps"), None);
        assert_eq!(last_line_ms("[offset:+200]\n[length:3:20]"), None);
    }

    #[test]
    fn rejects_lyrics_that_run_past_the_end_of_the_track() {
        let cand = |lrc: &str, dur: f64| Candidate {
            track_name: "Song".into(),
            artist_name: "Band".into(),
            duration: Some(dur),
            instrumental: false,
            plain_lyrics: None,
            synced_lyrics: Some(lrc.into()),
            ..Default::default()
        };
        // the record claims the right length but its lines run to 4:10 on a 3:20 track
        let long = [cand("[00:01.00]a\n[04:10.00]b", 200.0)];
        assert!(pick_best(&long, "Song", "Band", Some(200_000)).is_none());
        let fits = [cand("[00:01.00]a\n[03:18.00]b", 200.0)];
        assert!(pick_best(&fits, "Song", "Band", Some(200_000)).is_some());
        // a last line just past the end (outro credit, rounding) is still accepted
        let edge = [cand("[00:01.00]a\n[03:22.00]b", 200.0)];
        assert!(pick_best(&edge, "Song", "Band", Some(200_000)).is_some());
    }

    #[test]
    fn cleans_titles() {
        assert_eq!(clean_title("Blinding Lights (Official Video)"), "Blinding Lights");
        assert_eq!(clean_title("Song [Official Audio]"), "Song");
        assert_eq!(clean_title("Hey Jude - Remastered 2015"), "Hey Jude");
        assert_eq!(clean_title("Hello (feat. Someone)"), "Hello");
        assert_eq!(clean_title("Song (Live)"), "Song");
        assert_eq!(clean_title("Hurt - Live"), "Hurt");
        // meaningful brackets survive
        assert_eq!(clean_title("(I Can't Get No) Satisfaction"), "(I Can't Get No) Satisfaction");
        assert_eq!(clean_title("Sweet Child O' Mine"), "Sweet Child O' Mine");
        assert_eq!(clean_title("Paranoid Android"), "Paranoid Android");
        assert_eq!(clean_title("  Spaced   Out  "), "Spaced Out");
    }

    #[test]
    fn cleans_artists() {
        assert_eq!(clean_artist("Daft Punk - Topic"), "Daft Punk");
        assert_eq!(clean_artist("ArtistVEVO"), "Artist");
        assert_eq!(primary_artist("Drake, Future"), "Drake");
        assert_eq!(primary_artist("Calvin Harris & Rihanna"), "Calvin Harris");
        assert_eq!(primary_artist("Artist feat. Guest"), "Artist");
        assert_eq!(primary_artist("Solo Act"), "Solo Act");
    }

    #[test]
    fn percent_encoding() {
        assert_eq!(percent_encode("a b&c"), "a%20b%26c");
        assert_eq!(percent_encode("Beyoncé"), "Beyonc%C3%A9");
        assert_eq!(percent_encode("safe-_.~"), "safe-_.~");
    }

    #[test]
    fn builds_urls() {
        assert_eq!(
            get_url("A B", "C", Some("Alb"), Some(213)),
            "https://lrclib.net/api/get?track_name=A%20B&artist_name=C&album_name=Alb&duration=213"
        );
        assert_eq!(get_url("A", "C", Some("  "), None), "https://lrclib.net/api/get?track_name=A&artist_name=C");
        assert_eq!(search_url("A", "C"), "https://lrclib.net/api/search?track_name=A&artist_name=C");
    }

    fn cand(title: &str, artist: &str, dur: Option<f64>, synced: Option<&str>) -> Candidate {
        Candidate {
            track_name: title.into(),
            artist_name: artist.into(),
            duration: dur,
            instrumental: false,
            plain_lyrics: None,
            synced_lyrics: synced.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn picks_closest_duration_with_synced_lyrics() {
        let cands = vec![
            cand("Song", "Artist", Some(250.0), Some("[00:01.00] far")),
            cand("Song", "Artist", Some(201.0), Some("[00:01.00] near")),
            cand("Song", "Artist", Some(200.0), None),
        ];
        let best = pick_best(&cands, "Song", "Artist", Some(200_000)).unwrap();
        assert_eq!(best.synced_lyrics.as_deref(), Some("[00:01.00] near"));
    }

    #[test]
    fn rejects_wrong_duration_title_or_artist() {
        let cands = vec![cand("Song", "Artist", Some(260.0), Some("[00:01.00] x"))];
        assert!(pick_best(&cands, "Song", "Artist", Some(200_000)).is_none(), "60s off");
        let cands = vec![cand("Other Song", "Artist", Some(200.0), Some("[00:01.00] x"))];
        assert!(pick_best(&cands, "Song", "Artist", Some(200_000)).is_none(), "title");
        let cands = vec![cand("Song", "Someone Else", Some(200.0), Some("[00:01.00] x"))];
        assert!(pick_best(&cands, "Song", "Artist", Some(200_000)).is_none(), "artist");
    }

    #[test]
    fn tolerates_decorated_names_and_missing_duration() {
        let cands = vec![cand("Song", "Artist", Some(200.0), Some("[00:01.00] x"))];
        assert!(pick_best(&cands, "Song (Official Video)", "Artist - Topic", Some(201_000)).is_some());
        assert!(pick_best(&cands, "Song", "Artist", None).is_some());
    }

    #[test]
    fn prefers_exact_title_over_substring() {
        let cands = vec![
            cand("Song Extended Mix", "Artist", Some(200.0), Some("[00:01.00] sub")),
            cand("Song", "Artist", Some(200.0), Some("[00:01.00] exact")),
        ];
        let best = pick_best(&cands, "Song", "Artist", Some(200_000)).unwrap();
        assert_eq!(best.synced_lyrics.as_deref(), Some("[00:01.00] exact"));
    }

    // ---- client with a fake HTTP layer

    struct Fake {
        routes: HashMap<String, Result<Option<String>, String>>,
        calls: RefCell<Vec<String>>,
    }
    impl Fake {
        fn new() -> Self {
            Self { routes: HashMap::new(), calls: RefCell::new(vec![]) }
        }
    }
    impl HttpGet for &Fake {
        fn get(&self, url: &str) -> Result<Option<String>, String> {
            self.calls.borrow_mut().push(url.to_string());
            self.routes.get(url).cloned().unwrap_or(Ok(None))
        }
    }

    fn q() -> TrackQuery {
        TrackQuery {
            title: "Song (Official Video)".into(),
            artist: "Artist - Topic".into(),
            album: Some("Album".into()),
            duration_ms: Some(200_000),
        }
    }

    const REC: &str = r#"{"trackName":"Song","artistName":"Artist","duration":200,"instrumental":false,"plainLyrics":"la","syncedLyrics":"[00:01.00] la"}"#;

    #[test]
    fn exact_match_wins_and_is_cached() {
        let mut f = Fake::new();
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Ok(Some(REC.into())));
        let mut c = LyricsClient::new(&f);
        let r = c.lookup(&q()).unwrap().unwrap();
        assert_eq!(r.synced.as_deref(), Some("[00:01.00] la"));
        assert_eq!(r.source, "LRCLIB");
        // the exact record has no word timing, so one search looks for an equally good upload that has it
        assert_eq!(*f.calls.borrow(), vec![get_url("Song", "Artist", Some("Album"), Some(200)), search_url("Song", "Artist")]);
        c.lookup(&q()).unwrap();
        assert_eq!(f.calls.borrow().len(), 2, "second lookup is served from cache");
    }

    // ---- word timing (LRCLIB Lyricsfile)

    const LF: &str = "lines:\n  - text: la la\n    start_ms: 1000\n    end_ms: 2000\n    words:\n      - {text: 'la ', start_ms: 1000}\n      - {text: la, start_ms: 1500}\n";

    fn rec(dur: u32, word: bool) -> String {
        let extra = if word { format!(r#","hasWordSync":true,"lyricsfile":{}"#, serde_json::to_string(LF).unwrap()) } else { r#","hasWordSync":false,"lyricsfile":null"#.into() };
        format!(r#"{{"trackName":"Song","artistName":"Artist","duration":{dur},"instrumental":false,"plainLyrics":"la la","syncedLyrics":"[00:01.00] la la"{extra}}}"#)
    }

    const WORDS: &str = "[00:01.000]<00:01.000>la <00:01.500>la<00:02.000>\n";

    #[test]
    fn word_timing_from_the_lyricsfile_is_attached() {
        let mut f = Fake::new();
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Ok(Some(rec(200, true))));
        let mut c = LyricsClient::new(&f);
        let r = c.lookup(&q()).unwrap().unwrap();
        assert_eq!(r.synced.as_deref(), Some(WORDS));
        assert_eq!(f.calls.borrow().len(), 1, "a word-synced exact match needs no search");
    }

    #[test]
    fn an_equally_good_word_synced_upload_is_preferred() {
        let mut f = Fake::new();
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Ok(Some(rec(200, false))));
        f.routes.insert(search_url("Song", "Artist"), Ok(Some(format!("[{},{}]", rec(200, false), rec(200, true)))));
        let mut c = LyricsClient::new(&f);
        assert_eq!(c.lookup(&q()).unwrap().unwrap().synced.as_deref(), Some(WORDS));
    }

    #[test]
    fn a_worse_match_is_never_taken_for_its_word_timing() {
        let mut f = Fake::new();
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Ok(Some(rec(200, false))));
        // 3 s longer: inside the duration tolerance, but a worse match than the exact record
        f.routes.insert(search_url("Song", "Artist"), Ok(Some(format!("[{}]", rec(203, true)))));
        let mut c = LyricsClient::new(&f);
        assert_eq!(c.lookup(&q()).unwrap().unwrap().synced.as_deref(), Some("[00:01.00] la la"));
    }

    #[test]
    fn a_failed_word_timing_search_keeps_the_exact_match() {
        let mut f = Fake::new();
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Ok(Some(rec(200, false))));
        f.routes.insert(search_url("Song", "Artist"), Err("offline".into()));
        let mut c = LyricsClient::new(&f);
        assert_eq!(c.lookup(&q()).unwrap().unwrap().synced.as_deref(), Some("[00:01.00] la la"));
    }

    #[test]
    fn broken_word_timing_falls_back_to_line_level() {
        let mut f = Fake::new();
        let body = r#"{"trackName":"Song","artistName":"Artist","duration":200,"syncedLyrics":"[00:01.00] la la","hasWordSync":true,"lyricsfile":"lines: [oops"}"#;
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Ok(Some(body.into())));
        let mut c = LyricsClient::new(&f);
        assert_eq!(c.lookup(&q()).unwrap().unwrap().synced.as_deref(), Some("[00:01.00] la la"));
    }

    #[test]
    fn a_real_word_synced_record_reaches_the_ui_with_its_id_and_word_timing() {
        // LRCLIB 24154067 as /api/get returns it (lyric letters masked), through the real client.
        let body = include_str!("../../../tests/fixtures/lrclib-24154067-masked.json");
        let mut f = Fake::new();
        f.routes.insert(get_url("Loser", "Tame Impala", Some("Deadbeat"), Some(223)), Ok(Some(body.into())));
        let mut c = LyricsClient::new(&f);
        let q = TrackQuery { title: "Loser".into(), artist: "Tame Impala".into(), album: Some("Deadbeat".into()), duration_ms: Some(223_069) };
        let r = c.lookup(&q).unwrap().unwrap();
        assert_eq!(r.record_id, Some(24154067));
        let synced = r.synced.unwrap();
        assert_eq!(synced, include_str!("../../../tests/fixtures/lrclib-24154067-merged.lrc"));
        assert_eq!(synced.lines().filter(|l| l.contains('<')).count(), 29);
        assert_eq!(f.calls.borrow().len(), 1, "word-synced exact match: no extra search");
        // the id is sent to the UI as recordId, and left out when unknown
        let json = serde_json::to_value(LyricsResult { synced: None, plain: None, instrumental: false, source: "LRCLIB".into(), record_id: Some(7) }).unwrap();
        assert_eq!(json["recordId"], 7);
        let json = serde_json::to_value(LyricsResult { synced: None, plain: None, instrumental: false, source: "LRCLIB".into(), record_id: None }).unwrap();
        assert!(json.get("recordId").is_none());
    }

    // ---- same recording, different stored length (The Night We Met: Spotify 205 s, most uploads 208 s)

    fn timed(lrc: String, dur: f64, word: bool, id: i64) -> Candidate {
        let mut c = cand("Night", "Band", Some(dur), Some(&lrc));
        c.id = Some(id);
        if word {
            c.has_word_sync = true;
            c.lyricsfile = Some(LF.into());
        }
        c
    }

    fn lines_at(stamps: &[u64]) -> String {
        stamps.iter().map(|ms| format!("[{:02}:{:02}.{:02}]sung line\n", ms / 60000, (ms / 1000) % 60, (ms % 1000) / 10)).collect()
    }

    const NIGHT: [u64; 8] = [30_720, 37_990, 44_210, 51_440, 58_690, 65_950, 73_180, 80_400];

    #[test]
    fn same_recording_is_judged_by_line_stamps() {
        let a = timed(lines_at(&NIGHT), 205.0, false, 1);
        let near: Vec<u64> = NIGHT.iter().map(|t| t + 310).collect();
        assert!(same_recording(&a, &timed(lines_at(&near), 208.0, true, 2)), "300 ms apart: same recording");
        let shifted: Vec<u64> = NIGHT.iter().map(|t| t + 3000).collect();
        assert!(!same_recording(&a, &timed(lines_at(&shifted), 208.0, true, 2)), "3 s later throughout: another edit");
        assert!(!same_recording(&a, &timed(lines_at(&NIGHT[..5]), 208.0, true, 2)), "lines missing: another version");
        assert!(!same_recording(&timed(lines_at(&NIGHT[..3]), 205.0, false, 1), &timed(lines_at(&NIGHT[..3]), 208.0, true, 2)), "too few lines to tell");
    }

    #[test]
    fn a_word_synced_upload_of_the_same_recording_beats_a_closer_length() {
        let line_only = timed(lines_at(&NIGHT), 205.0, false, 39523120);
        let near: Vec<u64> = NIGHT.iter().map(|t| t + 310).collect();
        let words = timed(lines_at(&near), 208.0, true, 1001685);
        let cands = vec![line_only.clone(), words];
        assert_eq!(pick_best(&cands, "Night", "Band", Some(205_227)).unwrap().id, Some(1001685));
        // a word-synced upload whose lines are elsewhere is a different recording: the closer match stays
        let shifted: Vec<u64> = NIGHT.iter().map(|t| t + 3000).collect();
        let cands = vec![line_only, timed(lines_at(&shifted), 208.0, true, 7)];
        assert_eq!(pick_best(&cands, "Night", "Band", Some(205_227)).unwrap().id, Some(39523120));
    }

    #[test]
    fn the_exact_match_search_finds_the_same_recording_with_word_timing() {
        let near: Vec<u64> = NIGHT.iter().map(|t| t + 310).collect();
        let rec = |id: i64, dur: u32, lrc: String, word: bool| {
            let extra = if word { format!(r#","hasWordSync":true,"lyricsfile":{}"#, serde_json::to_string(LF).unwrap()) } else { String::new() };
            format!(r#"{{"id":{id},"trackName":"Song","artistName":"Artist","duration":{dur},"syncedLyrics":{}{extra}}}"#, serde_json::to_string(&lrc).unwrap())
        };
        let mut f = Fake::new();
        f.routes.insert(get_url("Song", "Artist", Some("Album"), Some(205)), Ok(Some(rec(39523120, 205, lines_at(&NIGHT), false))));
        f.routes.insert(search_url("Song", "Artist"), Ok(Some(format!("[{}]", rec(1001685, 208, lines_at(&near), true)))));
        let mut c = LyricsClient::new(&f);
        let q = TrackQuery { title: "Song".into(), artist: "Artist".into(), album: Some("Album".into()), duration_ms: Some(205_227) };
        assert_eq!(c.lookup(&q).unwrap().unwrap().record_id, Some(1001685));
    }

    #[test]
    fn unexpected_word_sync_fields_do_not_break_a_record() {
        let c: Candidate = serde_json::from_str(r#"{"trackName":"S","artistName":"A","syncedLyrics":"[00:01.00]x","hasWordSync":null,"lyricsfile":{"a":1}}"#).unwrap();
        assert!(!c.has_word_sync && c.lyricsfile.is_none() && !c.word_synced());
        assert_eq!(c.synced_lyrics.as_deref(), Some("[00:01.00]x"));
    }

    #[test]
    fn ties_prefer_word_timing_but_score_comes_first() {
        let mut plain = cand("Song", "Artist", Some(200.0), Some("[00:01.00] a"));
        let mut words = plain.clone();
        words.has_word_sync = true;
        words.lyricsfile = Some(LF.into());
        let cands = vec![plain.clone(), words.clone()];
        assert!(pick_best(&cands, "Song", "Artist", Some(200_000)).unwrap().word_synced());
        words.duration = Some(201.0);
        plain.duration = Some(200.0);
        let cands = vec![words, plain];
        assert!(!pick_best(&cands, "Song", "Artist", Some(200_000)).unwrap().word_synced(), "closer duration wins");
    }

    #[test]
    fn falls_back_to_search() {
        let mut f = Fake::new();
        f.routes.insert(search_url("Song", "Artist"), Ok(Some(format!("[{REC}]"))));
        let mut c = LyricsClient::new(&f);
        assert!(c.lookup(&q()).unwrap().is_some());
        assert_eq!(f.calls.borrow().len(), 2, "get then search");
    }

    #[test]
    fn misses_are_cached_but_errors_are_not() {
        let f = Fake::new();
        let mut c = LyricsClient::new(&f);
        assert_eq!(c.lookup(&q()).unwrap(), None);
        let n = f.calls.borrow().len();
        assert_eq!(c.lookup(&q()).unwrap(), None);
        assert_eq!(f.calls.borrow().len(), n, "miss cached");

        let mut f2 = Fake::new();
        f2.routes.insert(get_url("Song", "Artist", Some("Album"), Some(200)), Err("offline".into()));
        let mut c2 = LyricsClient::new(&f2);
        assert!(matches!(c2.lookup(&q()), Err(LookupError::Network(_))));
        let n = f2.calls.borrow().len();
        assert!(c2.lookup(&q()).is_err());
        assert!(f2.calls.borrow().len() > n, "error not cached, so it retries");
    }

    #[test]
    fn instrumental_is_reported() {
        let mut f = Fake::new();
        f.routes.insert(
            get_url("Song", "Artist", Some("Album"), Some(200)),
            Ok(Some(r#"{"trackName":"Song","artistName":"Artist","duration":200,"instrumental":true}"#.into())),
        );
        let mut c = LyricsClient::new(&f);
        let r = c.lookup(&q()).unwrap().unwrap();
        assert!(r.instrumental && r.synced.is_none());
    }

    #[test]
    fn garbage_json_is_a_miss_not_a_crash() {
        let mut f = Fake::new();
        f.routes.insert(search_url("Song", "Artist"), Ok(Some("<html>".into())));
        let mut c = LyricsClient::new(&f);
        assert_eq!(c.lookup(&q()).unwrap(), None);
    }

    #[test]
    fn empty_title_is_a_miss_without_network() {
        let f = Fake::new();
        let mut c = LyricsClient::new(&f);
        let r = c.lookup(&TrackQuery { title: "".into(), artist: "A".into(), album: None, duration_ms: None });
        assert_eq!(r.unwrap(), None);
        assert!(f.calls.borrow().is_empty());
    }
}

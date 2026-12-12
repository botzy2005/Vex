//! Diagnostic: run an LRCLIB record (JSON file) through VEX's real lyrics pipeline and print the result.
//! `cargo run -p vex-core --example merge_lrclib -- record.json`
use vex_core::lyrics::Candidate;

fn main() {
    let path = std::env::args().nth(1).expect("record.json");
    let body = std::fs::read_to_string(&path).expect("read");
    let c: Candidate = serde_json::from_str(&body).expect("parse record");
    let synced = c.synced_lyrics.clone().unwrap_or_default();
    let merged = c.lyricsfile.as_deref().and_then(|f| vex_core::lyricsfile::merge_word_timing(&synced, f));
    let timed = c.lyricsfile.as_deref().map(vex_core::lyricsfile::timed_lines).unwrap_or_default();
    eprintln!("record word_synced={} lyricsfile_lines_with_valid_words={} words={}", c.word_synced(), timed.len(), timed.iter().map(|t| t.words.len()).sum::<usize>());
    print!("{}", merged.unwrap_or(synced));
}

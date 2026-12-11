//! Developer-only playback timing log (redesign stage 3).
//!
//! Before VEX changes how it corrects the playback position or detects buffering, it measures how real players
//! report their position on a real PC. While the log is on, the media engine samples the OS media session every
//! [`SAMPLE_INTERVAL_MS`] and writes one CSV row per reading:
//!
//! * what the player reported (status, rate, position and the time the player says that position was valid),
//! * how old that report was (`update_age_ms`),
//! * the position VEX derives from it now (`reported_now_ms`),
//! * the position the UI is currently extrapolating from the last state it was sent (`ui_position_ms`), so
//!   `ui_position_ms - reported_now_ms` is exactly the error the lyrics are running with at that moment,
//! * whether this reading was sent to the UI (`emitted`).
//!
//! The island adds a row each time it shows a new lyric line, and the Developer page has a "Line started" button the
//! listener presses when they actually hear a line begin. Nothing else is recorded: no account data, no lyrics text.
//! The file stays on this PC until the user deletes it.

use crate::media::{sanitize_rate, MediaSession, PlaybackStatus, RawTimeline};
use std::io::{self, Write};

/// Sampling interval while the log is on (the normal poll is 500 ms; finer sampling shows the players' own cadence).
pub const SAMPLE_INTERVAL_MS: u64 = 100;
/// The log stops by itself after this many rows (about an hour of samples), so it cannot fill the disk.
pub const MAX_ROWS: u64 = 40_000;

/// Wall-clock epoch milliseconds (for rows written outside the polling tick, such as commands).
pub fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub const HEADER: &str = "wall_ms,kind,app,title,status,rate,start_ms,end_ms,position_ms,last_updated_ms,update_age_ms,reported_now_ms,emitted,ui_position_ms,note";

/// Where the UI believes playback is at `now_ms`, extrapolated from the last state it was sent (as `sync.ts` does).
pub fn ui_position_ms(s: &MediaSession, now_ms: u64) -> u64 {
    let mut pos = s.position_ms as f64;
    if s.status == PlaybackStatus::Playing && now_ms > s.position_updated_at {
        pos += (now_ms - s.position_updated_at) as f64 * sanitize_rate(s.playback_rate);
    }
    let pos = pos.max(0.0) as u64;
    s.duration_ms.map_or(pos, |d| pos.min(d))
}

/// What VEX computes from a raw reading at `now_ms` (the same maths as the session snapshot).
pub fn reported_now_ms(r: &RawTimeline, now_ms: u64) -> u64 {
    crate::media::compute_timeline(
        r.start_ms,
        r.end_ms,
        r.position_ms,
        r.last_updated_ms,
        now_ms,
        r.rate,
        r.status == "Playing",
    )
    .1
}

/// CSV field: quoted only when needed, quotes doubled, line breaks flattened.
pub fn csv(field: &str) -> String {
    let flat = field.replace(['\r', '\n'], " ");
    if flat.contains([',', '"']) || flat.starts_with(' ') || flat.ends_with(' ') {
        format!("\"{}\"", flat.replace('"', "\"\""))
    } else {
        flat
    }
}

fn opt<T: ToString>(v: Option<T>) -> String {
    v.map(|v| v.to_string()).unwrap_or_default()
}

pub struct TimingLog {
    out: Box<dyn Write + Send>,
    rows: u64,
}

impl TimingLog {
    /// Start a log on `out`, writing the header first.
    pub fn new(mut out: Box<dyn Write + Send>) -> io::Result<Self> {
        writeln!(out, "{HEADER}")?;
        out.flush()?;
        Ok(Self { out, rows: 0 })
    }

    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// True once the row limit is reached; the engine then closes the log.
    pub fn full(&self) -> bool {
        self.rows >= MAX_ROWS
    }

    fn row(&mut self, cells: [String; 15]) -> io::Result<()> {
        writeln!(self.out, "{}", cells.join(","))?;
        self.out.flush()?;
        self.rows += 1;
        Ok(())
    }

    /// One OS reading. `ui` is the state the UI holds after this tick (it may have just been sent: `emitted`).
    pub fn sample(&mut self, now_ms: u64, raw: Option<&RawTimeline>, ui: Option<&MediaSession>, emitted: bool) -> io::Result<()> {
        let ui_pos = ui.map(|s| ui_position_ms(s, now_ms));
        let cells = match raw {
            Some(r) => [
                now_ms.to_string(),
                "sample".into(),
                csv(&r.app_id),
                csv(&r.title),
                r.status.clone(),
                format!("{:.3}", r.rate),
                r.start_ms.to_string(),
                r.end_ms.to_string(),
                r.position_ms.to_string(),
                opt(r.last_updated_ms),
                opt(r.last_updated_ms.map(|u| now_ms as i64 - u as i64)),
                reported_now_ms(r, now_ms).to_string(),
                u8::from(emitted).to_string(),
                opt(ui_pos),
                String::new(),
            ],
            None => [
                now_ms.to_string(),
                "sample".into(),
                String::new(),
                String::new(),
                "none".into(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                u8::from(emitted).to_string(),
                opt(ui_pos),
                String::new(),
            ],
        };
        self.row(cells)
    }

    /// A non-sample event: `command` (sent to the player), `line` (the island showed a new lyric line),
    /// `heard` (the listener pressed "Line started"), `start` / `stop`.
    pub fn event(&mut self, now_ms: u64, kind: &str, note: &str, ui: Option<&MediaSession>) -> io::Result<()> {
        let mut cells: [String; 15] = Default::default();
        cells[0] = now_ms.to_string();
        cells[1] = csv(kind);
        if let Some(s) = ui {
            cells[2] = csv(&s.app_id);
            cells[3] = csv(&s.title);
            cells[13] = ui_position_ms(s, now_ms).to_string();
        }
        cells[14] = csv(note);
        self.row(cells)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Capabilities;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);
    impl Write for Buf {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl Buf {
        fn lines(&self) -> Vec<String> {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap().lines().map(str::to_string).collect()
        }
    }

    fn session(pos: u64, at: u64, status: PlaybackStatus) -> MediaSession {
        MediaSession {
            app_id: "Spotify.exe".into(),
            title: "Night Drive".into(),
            artist: "The Testers".into(),
            album: None,
            artwork_url: None,
            duration_ms: Some(200_000),
            position_ms: pos,
            position_updated_at: at,
            playback_rate: 1.0,
            status,
            capabilities: Capabilities::default(),
        }
    }

    fn raw(pos: i64, updated: u64, status: &str) -> RawTimeline {
        RawTimeline {
            app_id: "Spotify.exe".into(),
            title: "Night Drive, \"Live\"".into(),
            status: status.into(),
            rate: 1.0,
            start_ms: 0,
            end_ms: 200_000,
            position_ms: pos,
            last_updated_ms: Some(updated),
        }
    }

    #[test]
    fn writes_the_header_then_one_row_per_reading() {
        let buf = Buf::default();
        let mut log = TimingLog::new(Box::new(buf.clone())).unwrap();
        // the player last reported 10 s at t=1000; it is now t=1600; the UI was told 10.2 s at t=1100
        log.sample(1600, Some(&raw(10_000, 1000, "Playing")), Some(&session(10_200, 1100, PlaybackStatus::Playing)), false).unwrap();
        let lines = buf.lines();
        assert_eq!(lines[0], HEADER);
        let cells: Vec<&str> = lines[1].splitn(5, ',').collect();
        assert_eq!(&cells[..4], &["1600", "sample", "Spotify.exe", "\"Night Drive"]);
        assert!(lines[1].contains("\"Night Drive, \"\"Live\"\"\""), "{}", lines[1]);
        // age 600, VEX's reading 10 600, UI belief 10 700 (100 ms ahead)
        assert!(lines[1].ends_with(",1000,600,10600,0,10700,"), "{}", lines[1]);
        assert_eq!(log.rows(), 1);
    }

    #[test]
    fn paused_positions_are_not_extrapolated() {
        let s = session(5000, 1000, PlaybackStatus::Paused);
        assert_eq!(ui_position_ms(&s, 9000), 5000);
        assert_eq!(reported_now_ms(&raw(5000, 1000, "Paused"), 9000), 5000);
        assert_eq!(reported_now_ms(&raw(5000, 1000, "Changing"), 9000), 5000);
    }

    #[test]
    fn events_carry_the_ui_position_and_a_note() {
        let buf = Buf::default();
        let mut log = TimingLog::new(Box::new(buf.clone())).unwrap();
        log.event(2000, "heard", "", Some(&session(4000, 1000, PlaybackStatus::Playing))).unwrap();
        log.event(2100, "line", "index=3 at=4900", None).unwrap();
        let lines = buf.lines();
        assert_eq!(lines[1], "2000,heard,Spotify.exe,Night Drive,,,,,,,,,,5000,");
        assert_eq!(lines[2], "2100,line,,,,,,,,,,,,,index=3 at=4900");
    }

    #[test]
    fn stops_at_the_row_limit() {
        let mut log = TimingLog::new(Box::new(Buf::default())).unwrap();
        log.rows = MAX_ROWS - 1;
        assert!(!log.full());
        log.event(0, "x", "", None).unwrap();
        assert!(log.full());
    }

    #[test]
    fn csv_fields_are_escaped() {
        assert_eq!(csv("plain"), "plain");
        assert_eq!(csv("a,b"), "\"a,b\"");
        assert_eq!(csv("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv("two\nlines"), "two lines");
    }
}

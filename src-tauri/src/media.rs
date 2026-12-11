//! Runs the media engine on its own thread and bridges it to Tauri.

use vex_core::media::{
    run_loop, MediaEngine, MediaState, Msg, TransportCommand, UnavailableSource,
};
use serde::Serialize;
use std::{
    sync::{mpsc, Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};
use vex_core::media_timing::TimingLog;

/// The developer timing log, as the Developer page and the island see it.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimingStatus {
    pub enabled: bool,
    /// The file being written (or the last one written), if any.
    pub path: Option<String>,
    /// Rows in the last log when it was stopped.
    pub rows: Option<u64>,
}

pub struct MediaHandle {
    state: Arc<Mutex<MediaState>>,
    tx: mpsc::Sender<Msg>,
    timing: Mutex<TimingStatus>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl MediaHandle {
    pub fn state(&self) -> MediaState {
        self.state.lock().unwrap().clone()
    }

    /// Send a command to the player and wait (briefly) for its verdict.
    pub fn send(&self, cmd: TransportCommand) -> Result<(), String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(Msg::Command(cmd, reply_tx))
            .map_err(|_| "The media service has stopped.".to_string())?;
        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "The player did not respond in time.".to_string())?
    }

    pub fn timing_status(&self) -> TimingStatus {
        self.timing.lock().unwrap().clone()
    }

    /// Start or stop the developer timing log. A new log is a new CSV file in VEX's log folder.
    pub fn set_timing(&self, app: &AppHandle, enabled: bool) -> Result<TimingStatus, String> {
        let mut status = self.timing.lock().unwrap();
        if enabled == status.enabled {
            return Ok(status.clone());
        }
        let log = if enabled {
            let dir = app
                .path()
                .app_log_dir()
                .map_err(|e| format!("No log folder: {e}"))?
                .join("timing");
            std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
            let path = dir.join(format!("media-timing-{}.csv", now_ms()));
            let file = std::fs::File::create(&path).map_err(|e| format!("Could not create {}: {e}", path.display()))?;
            let log = TimingLog::new(Box::new(std::io::BufWriter::new(file))).map_err(|e| e.to_string())?;
            status.path = Some(path.display().to_string());
            Some(log)
        } else {
            None
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(Msg::SetLog(log, reply_tx))
            .map_err(|_| "The media service has stopped.".to_string())?;
        let rows = reply_rx.recv_timeout(Duration::from_secs(5)).ok();
        status.enabled = enabled;
        status.rows = if enabled { None } else { rows };
        Ok(status.clone())
    }

    /// Add a row to the timing log ("line": the island showed a new lyric line, "heard": the listener heard one start).
    pub fn timing_event(&self, kind: &str, note: &str) {
        if self.timing.lock().unwrap().enabled {
            let _ = self.tx.send(Msg::LogEvent(kind.to_string(), note.to_string()));
        }
    }
}

pub fn start(app: AppHandle) -> MediaHandle {
    let state = Arc::new(Mutex::new(MediaState::default()));
    let (tx, rx) = mpsc::channel();
    let shared = state.clone();

    std::thread::Builder::new()
        .name("vex-media".into())
        .spawn(move || {
            let on_state = move |s: &MediaState| {
                *shared.lock().unwrap() = s.clone();
                let _ = app.emit("media-state", s);
            };
            #[cfg(windows)]
            {
                crate::media_windows::init_com_for_this_thread();
                match crate::media_windows::WindowsSource::new() {
                    Ok(source) => run_loop(MediaEngine::new(source), rx, on_state, now_ms),
                    Err(e) => {
                        eprintln!("vex: Windows media sessions are unavailable: {e}");
                        let msg = format!("Windows media sessions are unavailable: {e}");
                        run_loop(
                            MediaEngine::new(UnavailableSource(msg)),
                            rx,
                            on_state,
                            now_ms,
                        )
                    }
                }
            }
            #[cfg(not(windows))]
            run_loop(
                MediaEngine::new(UnavailableSource(
                    "Media control is only available on Windows.".into(),
                )),
                rx,
                on_state,
                now_ms,
            );
        })
        .expect("failed to start the media thread");

    MediaHandle {
        state,
        tx,
        timing: Mutex::new(TimingStatus::default()),
    }
}

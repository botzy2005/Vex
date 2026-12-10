//! What the page shows about transfers: live progress, and the history of finished ones (saved on disk).
//!
//! This is only the *record*. The tasks that move bytes live in `xfer.rs`; they call into the hub to report progress.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use vex_core::{
    connect::{FileView, TransferView},
    jsonfile,
};

pub type Notifier = Arc<dyn Fn() + Send + Sync>;
/// Unix seconds.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;
/// Free bytes on the drive that holds a folder, or `None` when it cannot be found out.
pub type FreeSpaceFn = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// Finished transfers kept in the history.
pub const MAX_HISTORY: usize = 100;
/// Transfers (not yet finished) allowed per phone at once.
pub const MAX_ACTIVE_PER_DEVICE: usize = 3;
/// An offer nobody answers is declined after this long.
pub const OFFER_TIMEOUT: Duration = Duration::from_secs(120);
/// Space kept free on top of what a download needs.
pub const SPACE_MARGIN: u64 = 16 * 1024 * 1024;

const SPEED_WINDOW: Duration = Duration::from_millis(500);
const NOTIFY_EVERY: Duration = Duration::from_millis(250);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Dir {
    Send,
    Receive,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum St {
    /// Incoming offer waiting for the user.
    Offered,
    /// Our offer waiting for the phone.
    Waiting,
    Active,
    Done,
    Failed,
    Cancelled,
    Declined,
}

impl St {
    pub fn is_final(self) -> bool {
        matches!(self, St::Done | St::Failed | St::Cancelled | St::Declined)
    }

    fn name(self) -> &'static str {
        match self {
            St::Offered => "offered",
            St::Waiting => "waiting",
            St::Active => "active",
            St::Done => "done",
            St::Failed => "failed",
            St::Cancelled => "cancelled",
            St::Declined => "declined",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FileRec {
    pub name: String,
    pub size: u64,
    pub done: u64,
    /// `waiting`, `active`, `done`, `failed`, `skipped`.
    pub state: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub device_id: String,
    pub device_name: String,
    pub id: u32,
    pub dir: Dir,
    pub st: St,
    pub files: Vec<FileRec>,
    pub reason: Option<String>,
    pub started_ms: u64,
    pub finished_ms: Option<u64>,
    /// Local source files of a send, so it can be retried (never sent to the page).
    pub paths: Vec<String>,
    pub folder: Option<String>,
}

struct Item {
    rec: Record,
    sample_at: Instant,
    sample_bytes: u64,
    speed: f64,
}

impl Item {
    fn new(rec: Record) -> Self {
        let done = rec.files.iter().map(|f| f.done).sum();
        Self { rec, sample_at: Instant::now(), sample_bytes: done, speed: 0.0 }
    }

    fn done_bytes(&self) -> u64 {
        self.rec.files.iter().map(|f| f.done).sum()
    }

    fn total_bytes(&self) -> u64 {
        self.rec.files.iter().map(|f| f.size).sum()
    }
}

struct Inner {
    items: Vec<Item>,
    next_id: u32,
}

pub struct Hub {
    inner: Mutex<Inner>,
    path: PathBuf,
    notify: Notifier,
    clock: Clock,
    last_notify: Mutex<Instant>,
    dest: Mutex<PathBuf>,
    pub free_space: FreeSpaceFn,
    offer_timeout: Mutex<Duration>,
}

pub fn key_of(device_id: &str, id: u32) -> String {
    format!("{device_id}:{id}")
}

pub fn parse_key(key: &str) -> Option<(String, u32)> {
    let (d, i) = key.rsplit_once(':')?;
    Some((d.to_string(), i.parse().ok()?))
}

impl Hub {
    pub fn load(path: PathBuf, notify: Notifier, clock: Clock, default_dest: PathBuf, free_space: FreeSpaceFn) -> Arc<Self> {
        let (loaded, _) = jsonfile::load::<Vec<Record>>(&path);
        let mut items: Vec<Item> = loaded
            .unwrap_or_default()
            .into_iter()
            .take(MAX_HISTORY)
            .map(|mut r| {
                // VEX closed while this was running: it did not finish.
                if !r.st.is_final() {
                    r.st = St::Failed;
                    r.reason = Some("VEX was closed before this finished.".into());
                    r.finished_ms.get_or_insert(r.started_ms);
                }
                Item::new(r)
            })
            .collect();
        items.sort_by_key(|i| i.rec.started_ms);
        Arc::new(Self {
            inner: Mutex::new(Inner { items, next_id: 2 }),
            path,
            notify,
            clock,
            last_notify: Mutex::new(Instant::now() - NOTIFY_EVERY),
            dest: Mutex::new(default_dest),
            free_space,
            offer_timeout: Mutex::new(OFFER_TIMEOUT),
        })
    }

    pub fn now_ms(&self) -> u64 {
        (self.clock)() * 1000
    }

    pub fn dest(&self) -> PathBuf {
        lock(&self.dest).clone()
    }

    pub fn set_dest(&self, p: PathBuf) {
        *lock(&self.dest) = p;
        (self.notify)();
    }

    pub fn offer_timeout(&self) -> Duration {
        *lock(&self.offer_timeout)
    }

    #[cfg(test)]
    pub fn set_offer_timeout(&self, d: Duration) {
        *lock(&self.offer_timeout) = d;
    }

    /// A fresh id for a transfer this PC starts (even numbers; the phone uses odd ones).
    pub fn new_id(&self) -> u32 {
        let mut g = lock(&self.inner);
        let id = g.next_id;
        g.next_id = if id >= u32::MAX - 2 { 2 } else { id + 2 };
        id
    }

    pub fn add(&self, rec: Record) {
        {
            let mut g = lock(&self.inner);
            g.items.retain(|i| !(i.rec.device_id == rec.device_id && i.rec.id == rec.id && i.rec.st.is_final()));
            g.items.push(Item::new(rec));
        }
        self.notify_now();
    }

    pub fn state_of(&self, device_id: &str, id: u32) -> Option<St> {
        lock(&self.inner).items.iter().find(|i| i.rec.device_id == device_id && i.rec.id == id).map(|i| i.rec.st)
    }

    /// Unfinished transfers with this phone.
    pub fn open_count(&self, device_id: &str) -> usize {
        lock(&self.inner).items.iter().filter(|i| i.rec.device_id == device_id && !i.rec.st.is_final()).count()
    }

    pub fn is_open(&self, device_id: &str, id: u32) -> bool {
        self.state_of(device_id, id).is_some_and(|s| !s.is_final())
    }

    fn with(&self, device_id: &str, id: u32, f: impl FnOnce(&mut Item)) -> bool {
        let mut g = lock(&self.inner);
        match g.items.iter_mut().find(|i| i.rec.device_id == device_id && i.rec.id == id) {
            Some(i) => {
                f(i);
                true
            }
            None => false,
        }
    }

    /// Move to a new state. A transfer that already finished never changes again.
    pub fn set_state(&self, device_id: &str, id: u32, st: St, reason: Option<String>) {
        let now = self.now_ms();
        let mut became_final = false;
        self.with(device_id, id, |i| {
            if i.rec.st.is_final() {
                return;
            }
            i.rec.st = st;
            if reason.is_some() {
                i.rec.reason = reason;
            }
            if st.is_final() {
                i.rec.finished_ms = Some(now);
                became_final = true;
                for f in &mut i.rec.files {
                    if f.state == "active" || f.state == "waiting" {
                        f.state = if st == St::Done { "done".into() } else { "skipped".into() };
                        // A finished transfer reads as complete from its byte counts alone (the island draws its bar from them).
                        if st == St::Done {
                            f.done = f.size;
                        }
                    }
                }
            }
            if st == St::Active {
                i.sample_at = Instant::now();
                i.sample_bytes = i.done_bytes();
            }
        });
        if became_final {
            self.trim_and_save();
        }
        self.notify_now();
    }

    pub fn set_file_state(&self, device_id: &str, id: u32, idx: u32, state: &str) {
        self.with(device_id, id, |i| {
            if let Some(f) = i.rec.files.get_mut(idx as usize) {
                f.state = state.to_string();
            }
        });
        self.notify_now();
    }

    /// `done` bytes of file `idx` are now safely on the other side (or on disk).
    pub fn progress(&self, device_id: &str, id: u32, idx: u32, done: u64) {
        self.with(device_id, id, |i| {
            if let Some(f) = i.rec.files.get_mut(idx as usize) {
                f.done = done.min(f.size);
                if f.state == "waiting" {
                    f.state = "active".into();
                }
            }
            let bytes = i.done_bytes();
            let dt = i.sample_at.elapsed();
            if dt >= SPEED_WINDOW {
                let rate = bytes.saturating_sub(i.sample_bytes) as f64 / dt.as_secs_f64();
                i.speed = if i.speed <= 0.0 { rate } else { i.speed * 0.6 + rate * 0.4 };
                i.sample_at = Instant::now();
                i.sample_bytes = bytes;
            }
        });
        self.notify_throttled();
    }

    /// Where a received transfer is being saved.
    pub fn set_folder(&self, device_id: &str, id: u32, folder: &str) {
        self.with(device_id, id, |i| i.rec.folder = Some(folder.to_string()));
    }

    pub fn set_reason(&self, device_id: &str, id: u32, reason: &str) {
        self.with(device_id, id, |i| i.rec.reason = Some(reason.to_string()));
    }

    /// Everything unfinished with a phone ends because the link went away. Partial files stay on disk for a later retry.
    pub fn fail_open_for_device(&self, device_id: &str, reason: &str) {
        let now = self.now_ms();
        let mut any = false;
        {
            let mut g = lock(&self.inner);
            for i in g.items.iter_mut().filter(|i| i.rec.device_id == device_id && !i.rec.st.is_final()) {
                i.rec.st = if i.rec.st == St::Offered { St::Cancelled } else { St::Failed };
                i.rec.reason = Some(reason.to_string());
                i.rec.finished_ms = Some(now);
                for f in &mut i.rec.files {
                    if f.state == "active" || f.state == "waiting" {
                        f.state = "skipped".into();
                    }
                }
                any = true;
            }
        }
        if any {
            self.trim_and_save();
            self.notify_now();
        }
    }

    pub fn clear_history(&self) {
        lock(&self.inner).items.retain(|i| !i.rec.st.is_final());
        self.trim_and_save();
        self.notify_now();
    }

    /// For retry: the device and the original files of a finished send.
    pub fn retry_info(&self, key: &str) -> Result<(String, Vec<PathBuf>), String> {
        let (dev, id) = parse_key(key).ok_or("That transfer no longer exists.")?;
        let g = lock(&self.inner);
        let i = g.items.iter().find(|i| i.rec.device_id == dev && i.rec.id == id).ok_or("That transfer no longer exists.")?;
        if i.rec.dir != Dir::Send || !i.rec.st.is_final() || i.rec.st == St::Done {
            return Err("Only a failed or cancelled send can be retried.".into());
        }
        Ok((dev, i.rec.paths.iter().map(PathBuf::from).collect()))
    }

    pub fn view(&self) -> Vec<TransferView> {
        let g = lock(&self.inner);
        let mut v: Vec<TransferView> = g
            .items
            .iter()
            .map(|i| {
                let total = i.total_bytes();
                let done = i.done_bytes();
                let active = i.rec.st == St::Active;
                let speed = if active { i.speed as u64 } else { 0 };
                TransferView {
                    key: key_of(&i.rec.device_id, i.rec.id),
                    device_id: i.rec.device_id.clone(),
                    device_name: i.rec.device_name.clone(),
                    direction: if i.rec.dir == Dir::Send { "send" } else { "receive" }.into(),
                    state: i.rec.st.name().into(),
                    files: i.rec.files.iter().map(|f| FileView { name: f.name.clone(), size: f.size, done: f.done, state: f.state.clone() }).collect(),
                    total_bytes: total,
                    done_bytes: done,
                    speed_bps: speed,
                    eta_secs: if active && speed > 0 { Some(total.saturating_sub(done) / speed) } else { None },
                    reason: i.rec.reason.clone(),
                    started_ms: i.rec.started_ms,
                    finished_ms: i.rec.finished_ms,
                    can_retry: i.rec.dir == Dir::Send && matches!(i.rec.st, St::Failed | St::Cancelled) && !i.rec.paths.is_empty(),
                    folder: i.rec.folder.clone(),
                }
            })
            .collect();
        // Unfinished first (newest first), then the history (newest first).
        v.sort_by(|a, b| {
            let fa = a.finished_ms.is_some();
            let fb = b.finished_ms.is_some();
            fa.cmp(&fb).then(b.started_ms.cmp(&a.started_ms))
        });
        v
    }

    /// What the island needs: every unfinished transfer plus the `recent` most recently finished ones. These are the same
    /// records as the history (there is no second store); the list is only smaller, so it is cheap to send on every update.
    pub fn island_view(&self, recent: usize) -> Vec<TransferView> {
        let (open, mut done): (Vec<TransferView>, Vec<TransferView>) = self.view().into_iter().partition(|t| t.finished_ms.is_none());
        done.sort_by(|a, b| b.finished_ms.cmp(&a.finished_ms).then(b.started_ms.cmp(&a.started_ms)));
        done.truncate(recent);
        open.into_iter().chain(done).collect()
    }

    fn trim_and_save(&self) {
        let records: Vec<Record> = {
            let mut g = lock(&self.inner);
            let finals = g.items.iter().filter(|i| i.rec.st.is_final()).count();
            if finals > MAX_HISTORY {
                let mut drop = finals - MAX_HISTORY;
                g.items.retain(|i| {
                    if drop > 0 && i.rec.st.is_final() {
                        drop -= 1;
                        false
                    } else {
                        true
                    }
                });
            }
            g.items.iter().filter(|i| i.rec.st.is_final()).map(|i| i.rec.clone()).collect()
        };
        let _ = jsonfile::save(&self.path, &records);
    }

    fn notify_now(&self) {
        *lock(&self.last_notify) = Instant::now();
        (self.notify)();
    }

    fn notify_throttled(&self) {
        let due = {
            let mut l = lock(&self.last_notify);
            if l.elapsed() >= NOTIFY_EVERY {
                *l = Instant::now();
                true
            } else {
                false
            }
        };
        if due {
            (self.notify)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn hub(tag: &str) -> (Arc<Hub>, PathBuf, Arc<AtomicU64>) {
        let dir = std::env::temp_dir().join(format!("vex-hub-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let n = Arc::new(AtomicU64::new(0));
        let n2 = n.clone();
        let h = Hub::load(dir.join("t.json"), Arc::new(move || { n2.fetch_add(1, Ordering::SeqCst); }), Arc::new(|| 1000), dir.clone(), Arc::new(|_| None));
        (h, dir, n)
    }

    fn rec(dev: &str, id: u32, dir: Dir) -> Record {
        Record {
            device_id: dev.into(),
            device_name: "Phone".into(),
            id,
            dir,
            st: St::Waiting,
            files: vec![FileRec { name: "a".into(), size: 100, done: 0, state: "waiting".into() }, FileRec { name: "b".into(), size: 100, done: 0, state: "waiting".into() }],
            reason: None,
            started_ms: 1,
            finished_ms: None,
            paths: vec!["C:\\x\\a".into()],
            folder: None,
        }
    }

    #[test]
    fn ids_for_the_pc_are_even_and_unique() {
        let (h, _, _) = hub("ids");
        let ids: Vec<u32> = (0..5).map(|_| h.new_id()).collect();
        assert!(ids.iter().all(|i| i % 2 == 0 && *i > 0));
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len());
    }

    #[test]
    fn progress_state_and_totals() {
        let (h, _, _) = hub("prog");
        h.add(rec("d", 2, Dir::Send));
        h.set_state("d", 2, St::Active, None);
        h.progress("d", 2, 0, 60);
        h.progress("d", 2, 1, 5000); // clamped to the file size
        let v = &h.view()[0];
        assert_eq!((v.total_bytes, v.done_bytes, v.state.as_str()), (200, 160, "active"));
        assert_eq!(v.files[1].done, 100);
        assert_eq!(v.files[0].state, "active");
        assert_eq!(v.key, "d:2");
    }

    #[test]
    fn a_finished_transfer_never_changes_again_and_is_saved() {
        let (h, dir, _) = hub("final");
        h.add(rec("d", 2, Dir::Send));
        h.set_state("d", 2, St::Failed, Some("boom".into()));
        h.set_state("d", 2, St::Done, None);
        h.set_state("d", 2, St::Active, None);
        let v = &h.view()[0];
        assert_eq!((v.state.as_str(), v.reason.as_deref()), ("failed", Some("boom")));
        assert!(v.can_retry);
        assert!(v.finished_ms.is_some());
        let again = Hub::load(dir.join("t.json"), Arc::new(|| {}), Arc::new(|| 1), dir.clone(), Arc::new(|_| None));
        assert_eq!(again.view().len(), 1, "history survives a restart");
    }

    #[test]
    fn unfinished_work_found_at_startup_is_reported_as_failed() {
        let (h, dir, _) = hub("crash");
        let mut r = rec("d", 3, Dir::Receive);
        r.st = St::Active;
        jsonfile::save(&dir.join("t.json"), &vec![r]).unwrap();
        let again = Hub::load(dir.join("t.json"), Arc::new(|| {}), Arc::new(|| 1), dir.clone(), Arc::new(|_| None));
        let v = &again.view()[0];
        assert_eq!(v.state, "failed");
        assert!(v.reason.as_deref().unwrap().contains("closed"));
        drop(h);
    }

    #[test]
    fn losing_the_phone_fails_open_transfers_only() {
        let (h, _, _) = hub("lost");
        h.add(rec("d", 2, Dir::Send));
        h.set_state("d", 2, St::Active, None);
        let mut done = rec("d", 4, Dir::Send);
        done.st = St::Done;
        h.add(done);
        h.add(rec("other", 2, Dir::Send));
        h.fail_open_for_device("d", "Connection lost");
        let v = h.view();
        let get = |k: &str| v.iter().find(|t| t.key == k).unwrap().state.clone();
        assert_eq!(get("d:2"), "failed");
        assert_eq!(get("d:4"), "done");
        assert_eq!(get("other:2"), "waiting");
        assert_eq!(h.open_count("d"), 0);
        assert_eq!(h.open_count("other"), 1);
    }

    #[test]
    fn history_is_bounded_and_can_be_cleared() {
        let (h, _, _) = hub("bound");
        for i in 0..MAX_HISTORY as u32 + 20 {
            let mut r = rec("d", i * 2 + 2, Dir::Send);
            r.started_ms = i as u64;
            h.add(r);
            h.set_state("d", i * 2 + 2, St::Done, None);
        }
        assert_eq!(h.view().len(), MAX_HISTORY);
        h.add(rec("d", 9998, Dir::Send));
        h.clear_history();
        assert_eq!(h.view().len(), 1, "only the unfinished one stays");
    }

    #[test]
    fn only_failed_or_cancelled_sends_can_be_retried() {
        let (h, _, _) = hub("retry");
        h.add(rec("d", 2, Dir::Send));
        assert!(h.retry_info("d:2").is_err(), "still running");
        h.set_state("d", 2, St::Cancelled, None);
        assert_eq!(h.retry_info("d:2").unwrap().1, vec![PathBuf::from("C:\\x\\a")]);
        let mut r = rec("d", 3, Dir::Receive);
        r.st = St::Failed;
        h.add(r);
        assert!(h.retry_info("d:3").is_err(), "received files are sent again by the phone");
        assert!(h.retry_info("garbage").is_err());
        h.set_state("d", 2, St::Done, None);
    }

    #[test]
    fn progress_notifications_are_throttled() {
        let (h, _, n) = hub("throttle");
        h.add(rec("d", 2, Dir::Send));
        let before = n.load(Ordering::SeqCst);
        for i in 0..1000 {
            h.progress("d", 2, 0, i % 100);
        }
        assert!(n.load(Ordering::SeqCst) - before <= 2, "a burst of progress is one or two notifications");
    }

    #[test]
    fn the_island_list_is_the_history_made_shorter_not_a_second_store() {
        let (h, _, _) = hub("island");
        for i in 0..6u32 {
            let mut r = rec("d", i * 2 + 2, Dir::Send);
            r.started_ms = 10 + i as u64;
            h.add(r);
            h.set_state("d", i * 2 + 2, St::Done, None);
        }
        h.add(rec("d", 100, Dir::Receive));
        h.set_state("d", 100, St::Active, None);
        h.progress("d", 100, 0, 30);
        let full = h.view();
        let island = h.island_view(3);
        // everything unfinished, then the three most recent results
        assert_eq!(island.len(), 4);
        assert_eq!(island[0].key, "d:100");
        assert_eq!(island[0].state, "active");
        assert_eq!(island.iter().skip(1).map(|t| t.key.as_str()).collect::<Vec<_>>(), vec!["d:12", "d:10", "d:8"]);
        // each entry is identical to the one in the history list: same records, nothing copied elsewhere
        for t in &island {
            assert_eq!(Some(t), full.iter().find(|f| f.key == t.key));
        }
        assert_eq!(h.island_view(0).len(), 1, "no results wanted: only the unfinished one");
    }

    #[test]
    fn island_progress_completion_cancel_and_failure_are_reported_from_the_hub() {
        let (h, _, _) = hub("island-states");
        h.add(rec("d", 2, Dir::Send));
        h.set_state("d", 2, St::Active, None);
        h.progress("d", 2, 0, 50);
        assert_eq!(h.island_view(3)[0].done_bytes, 50);
        h.set_state("d", 2, St::Done, None);
        let v = &h.island_view(3)[0];
        assert_eq!((v.state.as_str(), v.done_bytes, v.total_bytes), ("done", 200, 200), "completion fills the bar");
        h.add(rec("d", 4, Dir::Send));
        h.set_state("d", 4, St::Cancelled, None);
        h.add(rec("d", 6, Dir::Receive));
        h.set_state("d", 6, St::Failed, Some("Wi-Fi lost".into()));
        let states: Vec<_> = h.island_view(3).iter().map(|t| (t.key.clone(), t.state.clone())).collect();
        assert!(states.contains(&("d:4".into(), "cancelled".into())));
        assert!(states.contains(&("d:6".into(), "failed".into())));
        assert!(h.island_view(3).iter().all(|t| t.state != "active" && t.state != "waiting"), "nothing stays active");
    }

    #[test]
    fn several_open_transfers_are_all_listed_and_a_disconnect_ends_them_then_a_new_one_starts_clean() {
        let (h, _, _) = hub("island-multi");
        h.add(rec("d", 2, Dir::Send));
        h.add(rec("d", 4, Dir::Send));
        h.add(rec("other", 2, Dir::Send));
        h.set_state("d", 2, St::Active, None);
        h.set_state("d", 4, St::Active, None);
        assert_eq!(h.island_view(3).iter().filter(|t| t.state == "active").count(), 2);
        // the phone drops: its transfers end as failed; another phone's stay
        h.fail_open_for_device("d", "Connection lost");
        let v = h.island_view(3);
        assert_eq!(v.iter().filter(|t| t.state == "failed" && t.reason.as_deref() == Some("Connection lost")).count(), 2);
        assert_eq!(v.iter().find(|t| t.key == "other:2").unwrap().state, "waiting");
        // it reconnects: a new transfer with a new id is a fresh open one, the failed ones stay as results
        let id = h.new_id();
        h.add(rec("d", id, Dir::Send));
        h.set_state("d", id, St::Active, None);
        let v = h.island_view(3);
        assert_eq!(v.iter().filter(|t| t.finished_ms.is_none()).count(), 2, "the new one and the other phone's");
        assert!(v.iter().any(|t| t.key == format!("d:{id}") && t.state == "active"));
    }

    #[test]
    fn keys_round_trip() {
        assert_eq!(parse_key(&key_of("abc", 42)), Some(("abc".into(), 42)));
        assert_eq!(parse_key("nope"), None);
        assert_eq!(parse_key("a:b"), None);
    }
}

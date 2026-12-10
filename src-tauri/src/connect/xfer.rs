//! Moving file bytes for one phone connection. Everything here belongs to a single connection task: the session loop
//! calls [`SessionXfer::on_message`] / [`SessionXfer::on_chunk`] for what arrives and [`SessionXfer::on_cmd`] for what the
//! user asked for, so the maps below need no locking. Progress is reported to the [`Hub`], which the page reads.
//!
//! * Receiving writes `<name>.<key>.vexpart`, hashes while writing, and only renames to the final name once the SHA-256
//!   matches. The final name is *reserved* with `create_new` first, so an existing file is never replaced.
//! * Sending reads in chunks, keeps at most [`WINDOW`] unacknowledged bytes in flight and never holds a whole file in memory.

use super::hub::{Dir, FileRec, Hub, Record, St, MAX_ACTIVE_PER_DEVICE, SPACE_MARGIN};
use std::{
    collections::HashMap,
    io::SeekFrom,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader, BufWriter},
    sync::mpsc,
    task::JoinHandle,
};
use vex_link::{
    message::{AcceptFile, Message},
    transfer::{
        chunk::{Chunk, CHUNK_SIZE},
        names::{partial_file_name, partial_key, unique_name},
        offer::{validate_offer, OfferFile},
        receiver::{FileError, FileReceiver},
        sender::FileSender,
    },
};

/// How long a sender waits for the phone to answer an offer (the phone's user has to tap Accept).
/// The reason both sides put in a `Cancel` message when the user cancelled on purpose. Any other reason means "stopped because
/// something went wrong" (see `on_peer_cancel`). The Android app uses the same text.
pub const USER_CANCEL: &str = "Cancelled";

const ACCEPT_WAIT: Duration = Duration::from_secs(150);
/// How long a sender waits for the receiver's verdict on a finished file.
const RESULT_WAIT: Duration = Duration::from_secs(120);
const WRITE_BUFFER: usize = 256 * 1024;

/// What the connection's writer task sends. Chunks and everything that must stay in order with them (offer, file-done)
/// go through the bounded `data` queue; replies (accept, ack, results, ping) use the unbounded `ctrl` queue, which the
/// writer serves first, so a full data queue can never stop an acknowledgement.
pub enum Out {
    Msg(Message),
    Chunk { id: u32, idx: u32, offset: u64, data: Vec<u8> },
    /// Send this, then end the connection.
    Last(Message),
}

#[derive(Clone)]
pub struct OutTx {
    pub ctrl: mpsc::UnboundedSender<Out>,
    pub data: mpsc::Sender<Out>,
}

impl OutTx {
    pub fn control(&self, m: Message) {
        let _ = self.ctrl.send(Out::Msg(m));
    }
}

/// What the user (or a timer) asks a connection to do.
pub enum XCmd {
    StartSend { id: u32, files: Vec<(OfferFile, PathBuf)> },
    Accept { id: u32 },
    Decline { id: u32 },
    Cancel { id: u32 },
    OfferTimeout { id: u32 },
}

pub type Post = Arc<dyn Fn(XCmd) + Send + Sync>;

enum SendEv {
    Accept(Vec<AcceptFile>),
    Decline(String),
    Ack { idx: u32, offset: u64 },
    Result { idx: u32, ok: bool, reason: Option<String> },
    Cancel,
}

struct SendHandle {
    tx: mpsc::UnboundedSender<SendEv>,
    task: JoinHandle<()>,
}

struct CurRecv {
    receiver: FileReceiver,
    writer: BufWriter<File>,
}

struct RecvJob {
    files: Vec<OfferFile>,
    dest: PathBuf,
    resume: Vec<u64>,
    parts: Vec<PathBuf>,
    cur: Option<CurRecv>,
    /// Index of the file being received (or about to be).
    next: u32,
    failed: u32,
}

pub struct SessionXfer {
    hub: Arc<Hub>,
    dev: String,
    dev_name: String,
    out: OutTx,
    post: Post,
    pending: HashMap<u32, Vec<OfferFile>>,
    recv: HashMap<u32, RecvJob>,
    send: HashMap<u32, SendHandle>,
}

fn existing_ancestor(p: &Path) -> PathBuf {
    let mut cur = p.to_path_buf();
    while !cur.exists() {
        match cur.parent() {
            Some(parent) => cur = parent.to_path_buf(),
            None => break,
        }
    }
    cur
}

/// Where a download may continue. A partial file only counts when the sender told us the source's modified time.
async fn resume_point(part: &Path, size: u64, modified: Option<u64>) -> u64 {
    match tokio::fs::metadata(part).await {
        Ok(m) if m.is_file() && modified.is_some() && m.len() <= size => m.len(),
        Ok(_) => {
            let _ = tokio::fs::remove_file(part).await;
            0
        }
        Err(_) => 0,
    }
}

/// Give a verified partial file its final name without ever replacing an existing file: the name is reserved with
/// `create_new` (atomic), then the partial is renamed over our own empty reservation.
fn finalize(part: &Path, dest: &Path, name: &str) -> std::io::Result<PathBuf> {
    let mut tried: Vec<String> = Vec::new();
    for _ in 0..1000 {
        let candidate = unique_name(name, |n| dest.join(n).exists() || tried.iter().any(|t| t == n));
        let target = dest.join(&candidate);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(f) => {
                drop(f);
                return match std::fs::rename(part, &target) {
                    Ok(()) => Ok(target),
                    Err(e) => {
                        let _ = std::fs::remove_file(&target);
                        Err(e)
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => tried.push(candidate),
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many files with that name"))
}

fn file_error_text(e: &FileError) -> &'static str {
    match e {
        FileError::HashMismatch => "The file did not arrive intact (its checksum did not match). Nothing was saved.",
        FileError::Incomplete { .. } => "The phone said it was finished before all of the file arrived.",
        FileError::BadHash => "The phone sent an invalid checksum.",
        FileError::OutOfOrder { .. } | FileError::TooMuch => "The phone sent data in an unexpected order.",
    }
}

impl SessionXfer {
    pub fn new(hub: Arc<Hub>, dev: String, dev_name: String, out: OutTx, post: Post) -> Self {
        Self { hub, dev, dev_name, out, post, pending: HashMap::new(), recv: HashMap::new(), send: HashMap::new() }
    }

    #[allow(clippy::too_many_arguments)] // one place builds every history record; a struct here would only move the list
    fn record(&self, id: u32, dir: Dir, st: St, files: &[OfferFile], reason: Option<String>, paths: Vec<String>, folder: Option<String>) -> Record {
        let now = self.hub.now_ms();
        Record {
            device_id: self.dev.clone(),
            device_name: self.dev_name.clone(),
            id,
            dir,
            st,
            files: files.iter().map(|f| FileRec { name: f.name.clone(), size: f.size, done: 0, state: "waiting".into() }).collect(),
            reason,
            started_ms: now,
            finished_ms: if st.is_final() { Some(now) } else { None },
            paths,
            folder,
        }
    }

    fn tidy(&mut self) {
        self.send.retain(|_, h| !h.task.is_finished());
    }

    // ------------------------------------------------------------ what arrives

    pub async fn on_message(&mut self, m: Message) {
        self.tidy();
        match m {
            Message::Offer { id, files } => self.on_offer(id, files).await,
            Message::Accept { id, files } => self.to_sender(id, SendEv::Accept(files)),
            Message::Decline { id, reason } => self.to_sender(id, SendEv::Decline(reason)),
            Message::Ack { id, idx, offset } => self.to_sender(id, SendEv::Ack { idx, offset }),
            Message::FileResult { id, idx, ok, reason } => self.to_sender(id, SendEv::Result { idx, ok, reason }),
            Message::FileDone { id, idx, sha256 } => self.on_file_done(id, idx, sha256).await,
            Message::Cancel { id, reason } => self.on_peer_cancel(id, &reason).await,
            _ => {}
        }
    }

    fn to_sender(&self, id: u32, ev: SendEv) {
        if let Some(h) = self.send.get(&id) {
            let _ = h.tx.send(ev);
        }
    }

    async fn on_offer(&mut self, id: u32, files: Vec<OfferFile>) {
        let decline = |me: &Self, reason: &str| me.out.control(Message::Decline { id, reason: reason.to_string() });
        let files = match validate_offer(id, &files, true) {
            Ok(f) => f,
            Err(_) => return decline(self, "That offer is not valid."),
        };
        if self.pending.contains_key(&id) || self.recv.contains_key(&id) || self.hub.is_open(&self.dev, id) {
            return decline(self, "That transfer is already in progress.");
        }
        let dest = self.hub.dest();
        let total: u64 = files.iter().map(|f| f.size).sum();
        let refuse = if self.hub.open_count(&self.dev) >= MAX_ACTIVE_PER_DEVICE {
            Some("Too many transfers at once. Wait for one to finish.".to_string())
        } else {
            (self.hub.free_space)(&existing_ancestor(&dest)).filter(|free| *free < total.saturating_add(SPACE_MARGIN)).map(|free| {
                format!("Not enough free space on this PC: {} needed, {} free.", human(total), human(free))
            })
        };
        if let Some(reason) = refuse {
            decline(self, &reason);
            let rec = self.record(id, Dir::Receive, St::Declined, &files, Some(reason), vec![], Some(dest.to_string_lossy().into_owned()));
            self.hub.add(rec);
            return;
        }
        let rec = self.record(id, Dir::Receive, St::Offered, &files, None, vec![], Some(dest.to_string_lossy().into_owned()));
        self.hub.add(rec);
        self.pending.insert(id, files);
        let (post, wait) = (self.post.clone(), self.hub.offer_timeout());
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            post(XCmd::OfferTimeout { id });
        });
    }

    async fn on_chunk_inner(&mut self, c: Chunk) -> Result<(), (String, bool)> {
        let Some(job) = self.recv.get_mut(&c.id) else { return Ok(()) };
        if c.idx < job.next {
            return Ok(()); // a straggler from a file that already finished
        }
        if c.idx != job.next || c.idx as usize >= job.files.len() {
            return Err(("The phone sent data for the wrong file.".into(), true));
        }
        if job.cur.is_none() {
            begin(job, c.idx).await.map_err(|e| (e, true))?;
        }
        let cur = job.cur.as_mut().unwrap();
        cur.receiver.accept(c.offset, &c.data).map_err(|e| (file_error_text(&e).to_string(), true))?;
        cur.writer.write_all(&c.data).await.map_err(|e| (format!("Could not write to the folder: {e}"), true))?;
        self.hub.progress(&self.dev, c.id, c.idx, cur.receiver.next_offset());
        if let Some(off) = cur.receiver.ack_due() {
            cur.writer.flush().await.map_err(|e| (format!("Could not write to the folder: {e}"), true))?;
            self.out.control(Message::Ack { id: c.id, idx: c.idx, offset: off });
        }
        Ok(())
    }

    pub async fn on_chunk(&mut self, c: Chunk) {
        let id = c.id;
        if let Err((reason, keep)) = self.on_chunk_inner(c).await {
            self.abort_recv(id, &reason, keep).await;
        }
    }

    async fn on_file_done(&mut self, id: u32, idx: u32, sha256: String) {
        let Some(job) = self.recv.get_mut(&id) else { return };
        if idx < job.next {
            return;
        }
        if idx != job.next || idx as usize >= job.files.len() {
            return self.abort_recv(id, "The phone finished the wrong file.", true).await;
        }
        if job.cur.is_none() {
            // An empty file, or one that was already complete on disk: no chunks were needed.
            if let Err(e) = begin(job, idx).await {
                return self.abort_recv(id, &e, true).await;
            }
        }
        let cur = job.cur.take().unwrap();
        let CurRecv { receiver, mut writer } = cur;
        let flushed = writer.flush().await;
        drop(writer);
        let name = job.files[idx as usize].name.clone();
        let part = job.parts[idx as usize].clone();
        let dest = job.dest.clone();
        let verdict: Result<(), String> = match (flushed, receiver.finish(&sha256)) {
            (Err(e), _) => Err(format!("Could not write to the folder: {e}")),
            (_, Err(e)) => {
                // A file the sender called finished, but that is short, too long or fails its checksum, is not a partial
                // to resume: a correct sender never does this, so the file is removed rather than left behind.
                let _ = tokio::fs::remove_file(&part).await;
                Err(file_error_text(&e).to_string())
            }
            (Ok(()), Ok(())) => match tokio::task::spawn_blocking(move || finalize(&part, &dest, &name)).await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) => Err(format!("Could not save the file: {e}")),
                Err(_) => Err("Could not save the file.".into()),
            },
        };
        let Some(job) = self.recv.get_mut(&id) else { return };
        match &verdict {
            Ok(()) => {
                let size = job.files[idx as usize].size;
                self.hub.progress(&self.dev, id, idx, size);
                self.hub.set_file_state(&self.dev, id, idx, "done");
                self.out.control(Message::FileResult { id, idx, ok: true, reason: None });
            }
            Err(reason) => {
                job.failed += 1;
                self.hub.set_file_state(&self.dev, id, idx, "failed");
                self.hub.set_reason(&self.dev, id, reason);
                self.out.control(Message::FileResult { id, idx, ok: false, reason: Some(reason.clone()) });
            }
        }
        job.next += 1;
        if job.next as usize == job.files.len() {
            let (failed, total) = (job.failed, job.files.len());
            self.recv.remove(&id);
            if failed == 0 {
                self.hub.set_state(&self.dev, id, St::Done, None);
            } else {
                let why = format!("{failed} of {total} file{} did not arrive.", if total == 1 { "" } else { "s" });
                self.hub.set_state(&self.dev, id, St::Failed, Some(why));
            }
        }
    }

    /// Stop receiving because something went wrong here. The phone is told; partial files stay unless `keep` is false.
    async fn abort_recv(&mut self, id: u32, reason: &str, keep: bool) {
        if let Some(mut job) = self.recv.remove(&id) {
            if let Some(mut cur) = job.cur.take() {
                let _ = cur.writer.flush().await;
            }
            if !keep {
                delete_parts(&job).await;
            }
        }
        self.out.control(Message::Cancel { id, reason: reason.to_string() });
        self.hub.set_state(&self.dev, id, St::Failed, Some(reason.to_string()));
    }

    /// The phone sent `Cancel`. A deliberate cancel carries the reason [`USER_CANCEL`] (or none) and is recorded as cancelled;
    /// any other reason is the phone reporting a problem (no space, a file it could not read) and is recorded as failed with that
    /// reason. The phone applies the same rule to the PC's messages, so both screens always say the same word.
    async fn on_peer_cancel(&mut self, id: u32, reason: &str) {
        let r = reason.trim();
        if r.is_empty() || r == USER_CANCEL {
            self.stop(id, "Cancelled on the phone.", false, St::Cancelled).await;
        } else {
            let why = format!("The phone stopped this transfer: {}", r.chars().take(120).collect::<String>());
            self.stop(id, &why, false, St::Failed).await;
        }
    }

    /// Drop everything about transfer `id`: partial files are deleted (someone cancelled on purpose) and the record ends.
    async fn stop(&mut self, id: u32, why: &str, tell_peer: bool, end: St) {
        if tell_peer {
            self.out.control(Message::Cancel { id, reason: USER_CANCEL.into() });
        }
        if let Some(h) = self.send.remove(&id) {
            let _ = h.tx.send(SendEv::Cancel);
            h.task.abort();
        }
        if let Some(mut job) = self.recv.remove(&id) {
            drop(job.cur.take());
            delete_parts(&job).await;
        }
        self.pending.remove(&id);
        self.hub.set_state(&self.dev, id, end, Some(why.to_string()));
    }

    // ------------------------------------------------------------ what the user asks

    pub async fn on_cmd(&mut self, cmd: XCmd) {
        self.tidy();
        match cmd {
            XCmd::StartSend { id, files } => self.start_send(id, files),
            XCmd::Accept { id } => self.accept(id).await,
            XCmd::Decline { id } => self.decline(id, "Declined on the PC.").await,
            XCmd::OfferTimeout { id } => {
                if self.pending.contains_key(&id) {
                    self.decline(id, "Nobody answered in time.").await;
                }
            }
            XCmd::Cancel { id } => {
                if self.pending.contains_key(&id) {
                    self.decline(id, "Declined on the PC.").await;
                } else if self.recv.contains_key(&id) || self.send.contains_key(&id) {
                    self.stop(id, "Cancelled on the PC.", true, St::Cancelled).await;
                }
            }
        }
    }

    async fn decline(&mut self, id: u32, reason: &str) {
        if self.pending.remove(&id).is_none() {
            return;
        }
        self.out.control(Message::Decline { id, reason: reason.to_string() });
        self.hub.set_state(&self.dev, id, St::Declined, Some(reason.to_string()));
    }

    async fn accept(&mut self, id: u32) {
        let Some(files) = self.pending.remove(&id) else { return };
        let dest = self.hub.dest();
        let refuse = |me: &Self, reason: String| {
            me.out.control(Message::Decline { id, reason: reason.clone() });
            me.hub.set_state(&me.dev, id, St::Declined, Some(reason));
        };
        if let Err(e) = tokio::fs::create_dir_all(&dest).await {
            return refuse(self, format!("Could not use the folder {}: {e}", dest.display()));
        }
        let mut resume = Vec::with_capacity(files.len());
        let mut parts = Vec::with_capacity(files.len());
        for (i, f) in files.iter().enumerate() {
            // Files with identical name, size and time in one offer each need their own partial file.
            let twin = files[..i].iter().filter(|o| o.name == f.name && o.size == f.size && o.modified == f.modified).count() as u32;
            let key = partial_key(&self.dev, &f.name, f.size, f.modified, twin);
            let part = dest.join(partial_file_name(&f.name, &key));
            resume.push(resume_point(&part, f.size, f.modified).await);
            parts.push(part);
        }
        let need: u64 = files.iter().zip(&resume).map(|(f, r)| f.size - r).sum();
        if let Some(free) = (self.hub.free_space)(&dest) {
            if free < need.saturating_add(SPACE_MARGIN) {
                return refuse(self, format!("Not enough free space on this PC: {} needed, {} free.", human(need), human(free)));
            }
        }
        self.hub.set_folder(&self.dev, id, &dest.to_string_lossy());
        self.hub.set_state(&self.dev, id, St::Active, None);
        for (i, r) in resume.iter().enumerate() {
            if *r > 0 {
                self.hub.progress(&self.dev, id, i as u32, *r);
            }
        }
        let accept: Vec<AcceptFile> = resume.iter().enumerate().map(|(i, r)| AcceptFile { idx: i as u32, resume_from: *r }).collect();
        self.out.control(Message::Accept { id, files: accept });
        self.recv.insert(id, RecvJob { files, dest, resume, parts, cur: None, next: 0, failed: 0 });
    }

    fn start_send(&mut self, id: u32, files: Vec<(OfferFile, PathBuf)>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let ctx = SendCtx { hub: self.hub.clone(), out: self.out.clone(), dev: self.dev.clone(), id };
        let task = tokio::spawn(run_send(ctx, files, rx));
        self.send.insert(id, SendHandle { tx, task });
    }

    /// The connection ended. Unfinished transfers fail; their partial files stay so a retry can continue.
    pub async fn on_disconnect(&mut self) {
        for (_, h) in self.send.drain() {
            h.task.abort();
        }
        for (_, mut job) in self.recv.drain() {
            if let Some(mut cur) = job.cur.take() {
                let _ = cur.writer.flush().await;
            }
        }
        self.pending.clear();
        self.hub.fail_open_for_device(&self.dev, "The connection to the phone was lost. Try again to continue where it stopped.");
    }
}

async fn delete_parts(job: &RecvJob) {
    for p in &job.parts {
        let _ = tokio::fs::remove_file(p).await;
    }
}

/// Open the partial file for `idx`, feed the bytes already there to the hash, and position at the end.
async fn begin(job: &mut RecvJob, idx: u32) -> Result<(), String> {
    let (size, resume, part) = (job.files[idx as usize].size, job.resume[idx as usize], job.parts[idx as usize].clone());
    let mut receiver = FileReceiver::new(size);
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&part)
        .await
        .map_err(|e| format!("Could not create a file in the folder: {e}"))?;
    if resume > 0 {
        let mut buf = vec![0u8; 1 << 20];
        let mut left = resume;
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..n]).await.map_err(|_| "The partly downloaded file changed. Send it again.".to_string())?;
            receiver.seed(&buf[..n]).map_err(|_| "The partly downloaded file is not valid.".to_string())?;
            left -= n as u64;
        }
    }
    file.set_len(resume).await.map_err(|e| format!("Could not write to the folder: {e}"))?;
    file.seek(SeekFrom::Start(resume)).await.map_err(|e| format!("Could not write to the folder: {e}"))?;
    job.cur = Some(CurRecv { receiver, writer: BufWriter::with_capacity(WRITE_BUFFER, file) });
    Ok(())
}

pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", b / 1e9)
    } else if bytes >= 1_000_000 {
        format!("{:.1} MB", b / 1e6)
    } else if bytes >= 1_000 {
        format!("{} kB", (b / 1e3).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

// ---------------------------------------------------------------- sending

struct SendCtx {
    hub: Arc<Hub>,
    out: OutTx,
    dev: String,
    id: u32,
}

enum Stop {
    Cancelled,
    Declined(String),
    Fail(String),
}

fn lost() -> Stop {
    Stop::Fail("The connection to the phone was lost. Try again to continue where it stopped.".into())
}

async fn run_send(ctx: SendCtx, files: Vec<(OfferFile, PathBuf)>, mut rx: mpsc::UnboundedReceiver<SendEv>) {
    match send_all(&ctx, &files, &mut rx).await {
        Ok(0) => ctx.hub.set_state(&ctx.dev, ctx.id, St::Done, None),
        Ok(n) => {
            let why = format!("{n} of {} file{} did not arrive.", files.len(), if files.len() == 1 { "" } else { "s" });
            ctx.hub.set_state(&ctx.dev, ctx.id, St::Failed, Some(why));
        }
        Err(Stop::Cancelled) => {}
        Err(Stop::Declined(r)) => ctx.hub.set_state(&ctx.dev, ctx.id, St::Declined, Some(if r.is_empty() { "The phone declined.".into() } else { r })),
        Err(Stop::Fail(reason)) => {
            ctx.out.control(Message::Cancel { id: ctx.id, reason: reason.chars().take(200).collect() });
            ctx.hub.set_state(&ctx.dev, ctx.id, St::Failed, Some(reason));
        }
    }
}

async fn send_all(ctx: &SendCtx, files: &[(OfferFile, PathBuf)], rx: &mut mpsc::UnboundedReceiver<SendEv>) -> Result<u32, Stop> {
    let offer: Vec<OfferFile> = files.iter().map(|(o, _)| o.clone()).collect();
    ctx.out.data.send(Out::Msg(Message::Offer { id: ctx.id, files: offer })).await.map_err(|_| lost())?;
    let accepted = loop {
        match tokio::time::timeout(ACCEPT_WAIT, rx.recv()).await {
            Err(_) => return Err(Stop::Fail("The phone did not answer. Open VEX Connect on the phone and try again.".into())),
            Ok(None) => return Err(lost()),
            Ok(Some(SendEv::Accept(a))) => break a,
            Ok(Some(SendEv::Decline(r))) => return Err(Stop::Declined(r)),
            Ok(Some(SendEv::Cancel)) => return Err(Stop::Cancelled),
            Ok(Some(_)) => {}
        }
    };
    let valid = accepted.len() == files.len() && accepted.iter().enumerate().all(|(i, a)| a.idx as usize == i && a.resume_from <= files[i].0.size);
    if !valid {
        return Err(Stop::Fail("The phone's answer did not match the offer.".into()));
    }
    ctx.hub.set_state(&ctx.dev, ctx.id, St::Active, None);
    let mut failed = 0;
    for (i, (o, path)) in files.iter().enumerate() {
        if !send_one(ctx, o, path, accepted[i].resume_from, rx).await? {
            failed += 1;
        }
    }
    Ok(failed)
}

fn handle_ev(ev: SendEv, sender: &mut FileSender, idx: u32) -> Result<(), Stop> {
    match ev {
        SendEv::Ack { idx: i, offset } if i == idx => sender.on_ack(offset).map_err(|_| Stop::Fail("The phone acknowledged data it was never sent.".into())),
        SendEv::Cancel => Err(Stop::Cancelled),
        SendEv::Decline(r) => Err(Stop::Declined(r)),
        _ => Ok(()),
    }
}

/// Returns whether the receiver confirmed the file.
async fn send_one(ctx: &SendCtx, o: &OfferFile, path: &Path, resume: u64, rx: &mut mpsc::UnboundedReceiver<SendEv>) -> Result<bool, Stop> {
    let (id, idx) = (ctx.id, o.idx);
    let read_err = |e: std::io::Error| Stop::Fail(format!("Could not read {}: {e}", o.name));
    let file = File::open(path).await.map_err(read_err)?;
    let len = file.metadata().await.map_err(read_err)?.len();
    if len != o.size {
        return Err(Stop::Fail(format!("{} changed after it was selected. Select it again.", o.name)));
    }
    let mut reader = BufReader::with_capacity(WRITE_BUFFER, file);
    let mut sender = FileSender::new(o.size);
    if resume > 0 {
        let mut buf = vec![0u8; 1 << 20];
        let mut left = resume;
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            reader.read_exact(&mut buf[..n]).await.map_err(read_err)?;
            sender.skip(&buf[..n]).map_err(|_| Stop::Fail("The resume point is not valid.".into()))?;
            left -= n as u64;
        }
        ctx.hub.progress(&ctx.dev, id, idx, resume);
    }
    ctx.hub.set_file_state(&ctx.dev, id, idx, "active");
    let mut buf = vec![0u8; CHUNK_SIZE];
    loop {
        while let Some(n) = sender.next_len() {
            reader.read_exact(&mut buf[..n]).await.map_err(read_err)?;
            let offset = sender.sent_chunk(&buf[..n]).map_err(|_| Stop::Fail("Internal error while sending.".into()))?;
            ctx.out.data.send(Out::Chunk { id, idx, offset, data: buf[..n].to_vec() }).await.map_err(|_| lost())?;
            ctx.hub.progress(&ctx.dev, id, idx, offset + n as u64);
            while let Ok(ev) = rx.try_recv() {
                handle_ev(ev, &mut sender, idx)?;
            }
        }
        if sender.is_done() {
            break;
        }
        // The window is full: wait for the receiver to confirm some of it.
        match rx.recv().await {
            None => return Err(lost()),
            Some(ev) => handle_ev(ev, &mut sender, idx)?,
        }
    }
    let sha = sender.finish().map_err(|_| Stop::Fail("Internal error while sending.".into()))?;
    ctx.out.data.send(Out::Msg(Message::FileDone { id, idx, sha256: sha })).await.map_err(|_| lost())?;
    loop {
        match tokio::time::timeout(RESULT_WAIT, rx.recv()).await {
            Err(_) => return Err(Stop::Fail("The phone did not confirm the file.".into())),
            Ok(None) => return Err(lost()),
            Ok(Some(SendEv::Result { idx: i, ok, reason })) if i == idx => {
                if ok {
                    ctx.hub.progress(&ctx.dev, id, idx, o.size);
                    ctx.hub.set_file_state(&ctx.dev, id, idx, "done");
                } else {
                    ctx.hub.set_file_state(&ctx.dev, id, idx, "failed");
                    if let Some(r) = reason {
                        ctx.hub.set_reason(&ctx.dev, id, &r.chars().take(200).collect::<String>());
                    }
                }
                return Ok(ok);
            }
            Ok(Some(SendEv::Cancel)) => return Err(Stop::Cancelled),
            Ok(Some(SendEv::Decline(r))) => return Err(Stop::Declined(r)),
            Ok(Some(_)) => {}
        }
    }
}

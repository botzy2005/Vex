//! Kotlin-facing wrapper around `vex-link`. All protocol rules stay in `vex-link` (shared with the PC and tested
//! there); this crate only turns them into objects Kotlin can hold. Frames that leave this crate are already
//! length-prefixed, ready to write to the socket; frames that arrive are fed to a [`FrameReader`].

use std::sync::{Arc, Mutex, MutexGuard};
use vex_link::{
    frame::{self, FrameDecoder, MODE_PAIR, MODE_SESSION},
    identity::{self, Identity},
    message::{AcceptFile, Message},
    pairing::{PairingSession, PairingState},
    payload::PairingPayload,
    session::SessionInitiator,
    transfer::{
        chunk::{Incoming, CHUNK_SIZE},
        names,
        offer::{self, OfferFile},
        receiver::FileReceiver,
        sender::FileSender,
    },
    transport::Transport,
};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum LinkFailure {
    #[error("{0}")]
    Failed(String),
}

impl From<vex_link::LinkError> for LinkFailure {
    fn from(e: vex_link::LinkError) -> Self {
        LinkFailure::Failed(e.to_string())
    }
}

type R<T> = Result<T, LinkFailure>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn key32(v: &[u8]) -> R<[u8; 32]> {
    v.try_into().map_err(|_| LinkFailure::Failed("a key must be 32 bytes".into()))
}

fn wire(body: &[u8]) -> R<Vec<u8>> {
    Ok(frame::encode(body)?)
}

// ---------------------------------------------------------------- identity

/// A new long-term secret key (32 bytes). The caller stores it encrypted (Android Keystore).
#[uniffi::export]
pub fn generate_secret() -> R<Vec<u8>> {
    Ok(Identity::generate()?.secret_bytes().to_vec())
}

#[uniffi::export]
pub fn public_key(secret: Vec<u8>) -> R<Vec<u8>> {
    Ok(Identity::from_secret(&secret)?.public.to_vec())
}

/// 32 hex characters identifying a device.
#[uniffi::export]
pub fn device_id(public: Vec<u8>) -> R<String> {
    Ok(identity::device_id(&key32(&public)?))
}

/// `xxxx-xxxx-xxxx-xxxx`, for people to compare.
#[uniffi::export]
pub fn fingerprint(public: Vec<u8>) -> R<String> {
    Ok(identity::fingerprint(&key32(&public)?))
}

// ---------------------------------------------------------------- QR code

#[derive(uniffi::Record)]
pub struct Ticket {
    pub pc_public: Vec<u8>,
    /// SHA-256 of the PC's TLS certificate; the phone accepts only a certificate with exactly this hash.
    pub tls_fingerprint: Vec<u8>,
    /// IPv4/IPv6 addresses as text.
    pub addresses: Vec<String>,
    pub port: u16,
    pub pc_name: String,
    pub expires: u64,
}

/// Validate scanned text. `now` is Unix seconds on this phone.
#[uniffi::export]
pub fn parse_ticket(text: String, now: u64) -> R<Ticket> {
    let p = PairingPayload::decode(&text, now)?;
    Ok(Ticket {
        pc_public: p.pc_public.to_vec(),
        tls_fingerprint: p.tls_fingerprint.to_vec(),
        addresses: p.addrs.iter().map(|a| a.to_string()).collect(),
        port: p.port,
        pc_name: p.pc_name,
        expires: p.expires,
    })
}

// ---------------------------------------------------------------- frames

#[derive(uniffi::Object)]
pub struct FrameReader {
    inner: Mutex<FrameDecoder>,
}

#[uniffi::export]
impl FrameReader {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self { inner: Mutex::new(FrameDecoder::new()) })
    }

    pub fn push(&self, bytes: Vec<u8>) {
        lock(&self.inner).push(&bytes);
    }

    /// The next complete frame, or null when more bytes are needed.
    pub fn next(&self) -> R<Option<Vec<u8>>> {
        Ok(lock(&self.inner).next_frame()?)
    }
}

// ---------------------------------------------------------------- pairing

#[derive(uniffi::Enum)]
pub enum PairingStatus {
    Handshaking,
    /// Show `code` and ask the user whether it matches the PC's screen.
    WaitingForUser { code: String, peer_name: String },
    WaitingForPeer,
    Paired { peer_name: String, peer_public: Vec<u8> },
    Declined,
}

#[derive(uniffi::Object)]
pub struct PairingClient {
    inner: Mutex<PairingSession>,
    first: Vec<u8>,
}

#[uniffi::export]
impl PairingClient {
    #[uniffi::constructor]
    pub fn new(secret: Vec<u8>, ticket_text: String, local_name: String, now: u64) -> R<Arc<Self>> {
        let id = Identity::from_secret(&secret)?;
        let payload = PairingPayload::decode(&ticket_text, now)?;
        let (session, first) = PairingSession::initiator(&id, &payload, &local_name, now)?;
        Ok(Arc::new(Self { inner: Mutex::new(session), first: wire(&frame::with_mode(MODE_PAIR, &first))? }))
    }

    /// The first bytes to send after connecting.
    pub fn first_message(&self) -> Vec<u8> {
        self.first.clone()
    }

    /// Feed one received frame; returns the byte blocks to send in reply (possibly none).
    pub fn handle(&self, frame: Vec<u8>) -> R<Vec<Vec<u8>>> {
        lock(&self.inner).handle(&frame)?.iter().map(|f| wire(f)).collect()
    }

    /// The user's answer to the code comparison; returns the bytes to send.
    pub fn confirm(&self, accepted: bool) -> R<Vec<u8>> {
        wire(&lock(&self.inner).confirm(accepted)?)
    }

    pub fn status(&self) -> PairingStatus {
        match lock(&self.inner).state() {
            PairingState::Handshaking => PairingStatus::Handshaking,
            PairingState::WaitingForUser { sas, peer_name } => PairingStatus::WaitingForUser { code: sas, peer_name },
            PairingState::WaitingForPeer => PairingStatus::WaitingForPeer,
            PairingState::Paired(p) => PairingStatus::Paired { peer_name: p.name, peer_public: p.public.to_vec() },
            PairingState::Declined => PairingStatus::Declined,
        }
    }
}

// ---------------------------------------------------------------- session

/// One file in an offer. Sizes and offsets are signed 64-bit here (Kotlin `Long`); the protocol rejects negatives.
#[derive(uniffi::Record, Clone)]
pub struct OfferFileInfo {
    pub idx: i32,
    pub name: String,
    pub size: i64,
    pub modified: Option<i64>,
}

#[derive(uniffi::Record, Clone)]
pub struct AcceptFileInfo {
    pub idx: i32,
    pub resume_from: i64,
}

#[derive(uniffi::Enum)]
pub enum SessionMessage {
    Hello { name: String, protocol: u32 },
    Ping { n: u64 },
    Pong { n: u64 },
    /// The PC removed this phone.
    Revoked,
    Bye,
    Error { code: String },
    /// File transfer (session version 2). The sender picks the id: odd for the phone, even for the PC.
    Offer { id: i32, files: Vec<OfferFileInfo> },
    Accept { id: i32, files: Vec<AcceptFileInfo> },
    Decline { id: i32, reason: String },
    Ack { id: i32, idx: i32, offset: i64 },
    FileDone { id: i32, idx: i32, sha256: String },
    FileResult { id: i32, idx: i32, ok: bool, reason: Option<String> },
    Cancel { id: i32, reason: String },
}

/// A decrypted message: either a control message or a piece of file data.
#[derive(uniffi::Enum)]
pub enum IncomingMessage {
    Control { message: SessionMessage },
    Chunk { id: i32, idx: i32, offset: i64, data: Vec<u8> },
}

fn bad(what: &str) -> LinkFailure {
    LinkFailure::Failed(format!("invalid {what}"))
}
fn to_u32(v: i32, what: &str) -> R<u32> {
    u32::try_from(v).map_err(|_| bad(what))
}
fn to_u64(v: i64, what: &str) -> R<u64> {
    u64::try_from(v).map_err(|_| bad(what))
}
fn from_u32(v: u32, what: &str) -> R<i32> {
    i32::try_from(v).map_err(|_| bad(what))
}
fn from_u64(v: u64, what: &str) -> R<i64> {
    i64::try_from(v).map_err(|_| bad(what))
}

fn offer_in(f: &OfferFileInfo) -> R<OfferFile> {
    Ok(OfferFile { idx: to_u32(f.idx, "file index")?, name: f.name.clone(), size: to_u64(f.size, "file size")?, modified: f.modified.map(|m| to_u64(m, "time")).transpose()? })
}

fn offer_out(f: &OfferFile) -> R<OfferFileInfo> {
    Ok(OfferFileInfo { idx: from_u32(f.idx, "file index")?, name: f.name.clone(), size: from_u64(f.size, "file size")?, modified: f.modified.map(|m| from_u64(m, "time")).transpose()? })
}

impl SessionMessage {
    fn into_wire(self) -> R<Message> {
        Ok(match self {
            SessionMessage::Hello { name, protocol } => Message::Hello { name, protocol },
            SessionMessage::Ping { n } => Message::Ping { n },
            SessionMessage::Pong { n } => Message::Pong { n },
            SessionMessage::Revoked => Message::Revoked,
            SessionMessage::Bye => Message::Bye,
            SessionMessage::Error { code } => Message::Error { code },
            SessionMessage::Offer { id, files } => Message::Offer { id: to_u32(id, "id")?, files: files.iter().map(offer_in).collect::<R<_>>()? },
            SessionMessage::Accept { id, files } => Message::Accept {
                id: to_u32(id, "id")?,
                files: files.iter().map(|f| Ok(AcceptFile { idx: to_u32(f.idx, "file index")?, resume_from: to_u64(f.resume_from, "offset")? })).collect::<R<_>>()?,
            },
            SessionMessage::Decline { id, reason } => Message::Decline { id: to_u32(id, "id")?, reason },
            SessionMessage::Ack { id, idx, offset } => Message::Ack { id: to_u32(id, "id")?, idx: to_u32(idx, "file index")?, offset: to_u64(offset, "offset")? },
            SessionMessage::FileDone { id, idx, sha256 } => Message::FileDone { id: to_u32(id, "id")?, idx: to_u32(idx, "file index")?, sha256 },
            SessionMessage::FileResult { id, idx, ok, reason } => Message::FileResult { id: to_u32(id, "id")?, idx: to_u32(idx, "file index")?, ok, reason },
            SessionMessage::Cancel { id, reason } => Message::Cancel { id: to_u32(id, "id")?, reason },
        })
    }
}

fn from_wire(m: Message) -> R<SessionMessage> {
    Ok(match m {
        Message::Hello { name, protocol } => SessionMessage::Hello { name, protocol },
        Message::Ping { n } => SessionMessage::Ping { n },
        Message::Pong { n } => SessionMessage::Pong { n },
        Message::Revoked => SessionMessage::Revoked,
        Message::Bye => SessionMessage::Bye,
        Message::Error { code } => SessionMessage::Error { code },
        Message::Offer { id, files } => SessionMessage::Offer { id: from_u32(id, "id")?, files: files.iter().map(offer_out).collect::<R<_>>()? },
        Message::Accept { id, files } => SessionMessage::Accept {
            id: from_u32(id, "id")?,
            files: files.iter().map(|f| Ok(AcceptFileInfo { idx: from_u32(f.idx, "file index")?, resume_from: from_u64(f.resume_from, "offset")? })).collect::<R<_>>()?,
        },
        Message::Decline { id, reason } => SessionMessage::Decline { id: from_u32(id, "id")?, reason },
        Message::Ack { id, idx, offset } => SessionMessage::Ack { id: from_u32(id, "id")?, idx: from_u32(idx, "file index")?, offset: from_u64(offset, "offset")? },
        Message::FileDone { id, idx, sha256 } => SessionMessage::FileDone { id: from_u32(id, "id")?, idx: from_u32(idx, "file index")?, sha256 },
        Message::FileResult { id, idx, ok, reason } => SessionMessage::FileResult { id: from_u32(id, "id")?, idx: from_u32(idx, "file index")?, ok, reason },
        Message::Cancel { id, reason } => SessionMessage::Cancel { id: from_u32(id, "id")?, reason },
        _ => return Err(LinkFailure::Failed("unexpected message".into())),
    })
}

enum Stage {
    Start(Box<SessionInitiator>),
    Open(Transport),
    Taken,
}

#[derive(uniffi::Object)]
pub struct SessionClient {
    stage: Mutex<Stage>,
    first: Vec<u8>,
}

#[uniffi::export]
impl SessionClient {
    #[uniffi::constructor]
    pub fn new(secret: Vec<u8>, pc_public: Vec<u8>) -> R<Arc<Self>> {
        let id = Identity::from_secret(&secret)?;
        let (init, first) = SessionInitiator::start(&id, &key32(&pc_public)?)?;
        Ok(Arc::new(Self { stage: Mutex::new(Stage::Start(Box::new(init))), first: wire(&frame::with_mode(MODE_SESSION, &first))? }))
    }

    pub fn first_message(&self) -> Vec<u8> {
        self.first.clone()
    }

    /// Process the PC's reply frame. Returns the bytes of the first encrypted message (`Hello`) to send.
    pub fn finish(&self, reply: Vec<u8>, my_name: String) -> R<Vec<u8>> {
        let mut g = lock(&self.stage);
        match std::mem::replace(&mut *g, Stage::Taken) {
            Stage::Start(init) => {
                let (t, hello) = init.finish(&reply, &my_name)?;
                *g = Stage::Open(t);
                wire(&hello)
            }
            other => {
                *g = other;
                Err(LinkFailure::Failed("session already started".into()))
            }
        }
    }

    pub fn seal(&self, message: SessionMessage) -> R<Vec<u8>> {
        let m = message.into_wire()?;
        match &mut *lock(&self.stage) {
            Stage::Open(t) => wire(&t.seal_message(&m)?),
            _ => Err(LinkFailure::Failed("session is not open".into())),
        }
    }

    /// One piece of a file, as an encrypted frame ready to write.
    pub fn seal_chunk(&self, id: i32, idx: i32, offset: i64, data: Vec<u8>) -> R<Vec<u8>> {
        let (id, idx, offset) = (to_u32(id, "id")?, to_u32(idx, "file index")?, to_u64(offset, "offset")?);
        match &mut *lock(&self.stage) {
            Stage::Open(t) => wire(&t.seal_chunk(id, idx, offset, &data)?),
            _ => Err(LinkFailure::Failed("session is not open".into())),
        }
    }

    /// Decrypt a control message only (used while the link is idle).
    pub fn open(&self, frame: Vec<u8>) -> R<SessionMessage> {
        match &mut *lock(&self.stage) {
            Stage::Open(t) => from_wire(t.open_message(&frame)?),
            _ => Err(LinkFailure::Failed("session is not open".into())),
        }
    }

    /// Decrypt a control message or a chunk of file data.
    pub fn open_incoming(&self, frame: Vec<u8>) -> R<IncomingMessage> {
        match &mut *lock(&self.stage) {
            Stage::Open(t) => match t.open_incoming(&frame)? {
                Incoming::Control(m) => Ok(IncomingMessage::Control { message: from_wire(m)? }),
                Incoming::Chunk(c) => Ok(IncomingMessage::Chunk { id: from_u32(c.id, "id")?, idx: from_u32(c.idx, "file index")?, offset: from_u64(c.offset, "offset")?, data: c.data }),
            },
            _ => Err(LinkFailure::Failed("session is not open".into())),
        }
    }
}

// ---------------------------------------------------------------- file transfer helpers

/// The session version that supports file transfer.
#[uniffi::export]
pub fn session_version() -> u32 {
    vex_link::SESSION_VERSION
}

/// Bytes of file data per chunk this implementation sends.
#[uniffi::export]
pub fn chunk_size() -> i32 {
    CHUNK_SIZE as i32
}

/// Check what the PC offers (`from_phone` is false). Returns the files with clean names, or fails when the offer is not acceptable.
#[uniffi::export]
pub fn validate_offer(id: i32, files: Vec<OfferFileInfo>, from_phone: bool) -> R<Vec<OfferFileInfo>> {
    let input: Vec<OfferFile> = files.iter().map(offer_in).collect::<R<_>>()?;
    offer::validate_offer(to_u32(id, "id")?, &input, from_phone)?.iter().map(offer_out).collect()
}

/// A safe single-segment file name: no path, no characters Windows forbids, never empty.
#[uniffi::export]
pub fn sanitize_file_name(raw: String) -> String {
    names::sanitize_name(&raw)
}

/// `name`, or `name (1)`, `name (2)`... (before the extension) so that it is not in `existing` (compared ignoring case).
#[uniffi::export]
pub fn unique_file_name(name: String, existing: Vec<String>) -> String {
    let lower: std::collections::HashSet<String> = existing.iter().map(|n| n.to_lowercase()).collect();
    names::unique_name(&name, |c| lower.contains(&c.to_lowercase()))
}

/// True for the name of an unfinished download created by VEX (so old ones can be cleaned up and nothing else is touched).
#[uniffi::export]
pub fn is_partial_file_name(name: String) -> bool {
    names::is_partial_file_name(&name)
}

/// Name of the temporary file a download is written to until it has been verified.
#[uniffi::export]
/// `occurrence` is how many files before this one in the same offer have the same name, size and time.
pub fn partial_file_name(name: String, device_id: String, size: i64, modified: Option<i64>, occurrence: i32) -> R<String> {
    let occurrence = u32::try_from(occurrence).map_err(|_| LinkFailure::Failed("invalid file position".into()))?;
    let key = names::partial_key(&device_id, &name, to_u64(size, "file size")?, modified.map(|m| to_u64(m, "time")).transpose()?, occurrence);
    Ok(names::partial_file_name(&name, &key))
}

fn file_err(e: vex_link::transfer::receiver::FileError) -> LinkFailure {
    use vex_link::transfer::receiver::FileError::*;
    LinkFailure::Failed(
        match e {
            OutOfOrder { .. } => "file data arrived out of order",
            TooMuch => "more file data than was offered",
            Incomplete { .. } => "the file is incomplete",
            HashMismatch => "the file did not match its checksum",
            BadHash => "the checksum was not valid",
        }
        .to_string(),
    )
}

/// Sending one file: how much to send next, hashing, and acknowledgements. Does no I/O.
#[derive(uniffi::Object)]
pub struct FileSendState {
    inner: Mutex<Option<FileSender>>,
}

fn with_sender<T>(s: &FileSendState, f: impl FnOnce(&mut FileSender) -> R<T>) -> R<T> {
    match lock(&s.inner).as_mut() {
        Some(x) => f(x),
        None => Err(LinkFailure::Failed("this file was already finished".into())),
    }
}

#[uniffi::export]
impl FileSendState {
    #[uniffi::constructor]
    pub fn new(size: i64) -> R<Arc<Self>> {
        Ok(Arc::new(Self { inner: Mutex::new(Some(FileSender::new(to_u64(size, "file size")?))) }))
    }

    /// Resuming: the receiver already has these first bytes. Feed them in order; they are hashed but not sent.
    pub fn skip(&self, prefix: Vec<u8>) -> R<()> {
        with_sender(self, |s| s.skip(&prefix).map_err(file_err))
    }

    /// How many bytes to read and send next, or null when all was sent or the window is full (wait for an acknowledgement).
    pub fn next_len(&self) -> Option<i32> {
        lock(&self.inner).as_ref().and_then(|s| s.next_len()).map(|n| n as i32)
    }

    /// Record that `data` is being sent; returns the offset it belongs at.
    pub fn sent_chunk(&self, data: Vec<u8>) -> R<i64> {
        with_sender(self, |s| from_u64(s.sent_chunk(&data).map_err(file_err)?, "offset"))
    }

    pub fn on_ack(&self, offset: i64) -> R<()> {
        let o = to_u64(offset, "offset")?;
        with_sender(self, |s| s.on_ack(o).map_err(file_err))
    }

    pub fn sent(&self) -> i64 {
        lock(&self.inner).as_ref().map(|s| s.sent() as i64).unwrap_or(0)
    }

    pub fn acked(&self) -> i64 {
        lock(&self.inner).as_ref().map(|s| s.acked() as i64).unwrap_or(0)
    }

    pub fn is_done(&self) -> bool {
        lock(&self.inner).as_ref().map(|s| s.is_done()).unwrap_or(true)
    }

    /// The SHA-256 of the whole file (64 hex characters). Only valid once everything was sent, and only once.
    pub fn finish(&self) -> R<String> {
        match lock(&self.inner).take() {
            Some(s) => s.finish().map_err(file_err),
            None => Err(LinkFailure::Failed("this file was already finished".into())),
        }
    }
}

/// Receiving one file: order, size and the running hash. Does no I/O; write the bytes first, then ask for the acknowledgement.
#[derive(uniffi::Object)]
pub struct FileReceiveState {
    inner: Mutex<Option<FileReceiver>>,
}

fn with_receiver<T>(s: &FileReceiveState, f: impl FnOnce(&mut FileReceiver) -> R<T>) -> R<T> {
    match lock(&s.inner).as_mut() {
        Some(x) => f(x),
        None => Err(LinkFailure::Failed("this file was already finished".into())),
    }
}

#[uniffi::export]
impl FileReceiveState {
    #[uniffi::constructor]
    pub fn new(size: i64) -> R<Arc<Self>> {
        Ok(Arc::new(Self { inner: Mutex::new(Some(FileReceiver::new(to_u64(size, "file size")?))) }))
    }

    /// Resuming: the first bytes of the file are already on disk. Feed them in order (in pieces of any size) so the final
    /// checksum still covers the whole file. Only valid before any new data was accepted.
    pub fn seed(&self, prefix: Vec<u8>) -> R<()> {
        with_receiver(self, |r| r.seed(&prefix).map_err(file_err))
    }

    /// Where the next byte must be.
    pub fn next_offset(&self) -> i64 {
        lock(&self.inner).as_ref().map(|r| r.next_offset() as i64).unwrap_or(0)
    }

    pub fn is_complete(&self) -> bool {
        lock(&self.inner).as_ref().map(|r| r.is_complete()).unwrap_or(false)
    }

    /// Check a chunk and add it to the hash. Then write `data` to the file.
    pub fn accept(&self, offset: i64, data: Vec<u8>) -> R<()> {
        let o = to_u64(offset, "offset")?;
        with_receiver(self, |r| r.accept(o, &data).map_err(file_err))
    }

    /// An acknowledgement to send, once enough new bytes are written (and at the end of the file). Each offset is returned once.
    pub fn ack_due(&self) -> Option<i64> {
        lock(&self.inner).as_mut().and_then(|r| r.ack_due()).map(|o| o as i64)
    }

    /// Compare with the SHA-256 the sender claims. Fails (and the file must be deleted) on any mismatch.
    pub fn finish(&self, claimed: String) -> R<()> {
        match lock(&self.inner).take() {
            Some(r) => r.finish(&claimed).map_err(file_err),
            None => Err(LinkFailure::Failed("this file was already finished".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vex_link::{pairing::PairingHost, session::{SessionResponder, Trust}};

    /// The Kotlin-facing objects can pair with the PC side and then run a session, end to end, in memory.
    #[test]
    fn phone_objects_interoperate_with_the_pc_side() {
        let pc = Identity::generate().unwrap();
        let host = PairingHost::with_secret(pc.clone(), "PC", [3; 16], 1_100);
        let text = host.payload(vec!["192.168.1.2".parse().unwrap()], 47821, [9; 32]).encode();
        let t = parse_ticket(text.clone(), 1_000).unwrap();
        assert_eq!(t.addresses, vec!["192.168.1.2".to_string()]);
        assert!(parse_ticket(text.clone(), 5_000).is_err(), "expired");

        let secret = generate_secret().unwrap();
        let client = PairingClient::new(secret.clone(), text, "Nord".into(), 1_000).unwrap();
        let mut host = host;
        let mut pc_side = host.accept(1_000).unwrap();

        let reader = FrameReader::new();
        let mut to_pc = vec![client.first_message()];
        let mut guard = 0;
        // Only the very first frame of a connection carries the mode byte. Later frames are ciphertext, whose first byte
        // can by chance be 'P' or 'S', so they must never be inspected for one (this test once did, and failed ~1 run in 50).
        let mut first_frame = true;
        loop {
            guard += 1;
            assert!(guard < 20);
            for bytes in to_pc.drain(..) {
                let r = FrameReader::new();
                r.push(bytes);
                let f = r.next().unwrap().unwrap();
                let body = if first_frame {
                    first_frame = false;
                    frame::split_mode(&f).expect("first frame has a mode byte").1.to_vec()
                } else {
                    f
                };
                for out in pc_side.handle(&body).unwrap() {
                    reader.push(wire(&out).unwrap());
                }
            }
            while let Some(f) = reader.next().unwrap() {
                to_pc.extend(client.handle(f).unwrap());
            }
            if to_pc.is_empty() {
                break;
            }
        }
        let PairingStatus::WaitingForUser { code, .. } = client.status() else { panic!("expected a code") };
        assert!(matches!(pc_side.state(), PairingState::WaitingForUser { ref sas, .. } if *sas == code));
        let c = client.confirm(true).unwrap();
        let r = FrameReader::new();
        r.push(c);
        pc_side.handle(&r.next().unwrap().unwrap()).unwrap();
        let pc_confirm = pc_side.confirm(true).unwrap();
        let r = FrameReader::new();
        r.push(wire(&pc_confirm).unwrap());
        client.handle(r.next().unwrap().unwrap()).unwrap();
        assert!(matches!(client.status(), PairingStatus::Paired { .. }));

        // Session with the same keys.
        let phone_pub = public_key(secret.clone()).unwrap();
        let s = SessionClient::new(secret, pc.public.to_vec()).unwrap();
        let r = FrameReader::new();
        r.push(s.first_message());
        let f = r.next().unwrap().unwrap();
        let (_, m1) = frame::split_mode(&f).unwrap();
        let (m2, mut pc_t, verdict) = SessionResponder::respond(&pc, m1, |k| if k.to_vec() == phone_pub { Trust::Trusted } else { Trust::Unknown }).unwrap();
        assert_eq!(verdict, Trust::Trusted);
        r.push(wire(&m2).unwrap());
        let hello = s.finish(r.next().unwrap().unwrap(), "Nord".into()).unwrap();
        r.push(hello);
        assert!(matches!(pc_t.open_message(&r.next().unwrap().unwrap()).unwrap(), Message::Hello { .. }));
        r.push(wire(&pc_t.seal_message(&Message::Ping { n: 4 }).unwrap()).unwrap());
        assert!(matches!(s.open(r.next().unwrap().unwrap()).unwrap(), SessionMessage::Ping { n: 4 }));
        assert!(s.seal(SessionMessage::Pong { n: 4 }).is_ok());
    }

    /// The phone-side state objects drive a whole transfer, including a resume, and agree with each other's checksums.
    #[test]
    fn send_and_receive_state_objects_resume_and_verify() {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let cut = 100_000usize; // the receiver already has the first 100 000 bytes on disk
        let tx = FileSendState::new(data.len() as i64).unwrap();
        let rx = FileReceiveState::new(data.len() as i64).unwrap();
        // both sides hash the skipped prefix, in different piece sizes
        for piece in data[..cut].chunks(30_000) {
            rx.seed(piece.to_vec()).unwrap();
        }
        for piece in data[..cut].chunks(64_000) {
            tx.skip(piece.to_vec()).unwrap();
        }
        assert_eq!(rx.next_offset(), cut as i64);
        let mut pos = cut;
        while let Some(n) = tx.next_len() {
            let piece = data[pos..pos + n as usize].to_vec();
            let at = tx.sent_chunk(piece.clone()).unwrap();
            assert_eq!(at, pos as i64);
            rx.accept(at, piece).unwrap();
            if let Some(off) = rx.ack_due() {
                tx.on_ack(off).unwrap();
            }
            pos += n as usize;
        }
        assert!(tx.is_done() && rx.is_complete());
        let sha = tx.finish().unwrap();
        assert!(rx.finish(sha.clone()).is_ok());
        assert!(tx.finish().is_err(), "a file can only be finished once");
        // a flipped byte in the skipped prefix is caught by the final checksum
        let bad = FileReceiveState::new(4).unwrap();
        bad.seed(vec![1, 2, 3]).unwrap();
        bad.accept(3, vec![4]).unwrap();
        let good = FileSendState::new(4).unwrap();
        good.skip(vec![1, 2, 9]).unwrap();
        good.sent_chunk(vec![4]).unwrap();
        assert!(bad.finish(good.finish().unwrap()).is_err());
    }
}

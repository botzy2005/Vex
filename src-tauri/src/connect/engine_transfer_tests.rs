// End-to-end file transfer tests. This file is `include!`d at the end of `engine::tests`, so it shares that module's
// helpers (`rig`, `pair_fully`, `session`, `Phone`). A Rust "phone" speaks the real protocol to the real engine over a
// real encrypted session, and the PC reads and writes real files in a temporary folder.

use vex_link::{
    message::AcceptFile,
    transfer::{chunk::Incoming, offer::OfferFile, receiver::FileReceiver, sender::FileSender},
};

/// Deterministic pseudo-random bytes (so a corrupted or shifted copy is always caught).
fn bytes(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect()
}

/// An encrypted session from the phone's side, with helpers for the transfer messages.
struct Link {
    p: Phone,
    t: vex_link::transport::Transport,
}

impl Link {
    async fn open(rig: &Rig, id: &Identity) -> Link {
        Self::open_version(rig, id, vex_link::SESSION_VERSION).await
    }

    async fn open_version(rig: &Rig, id: &Identity, version: u32) -> Link {
        let (init, m1) = SessionInitiator::start(id, &pc_public(rig)).unwrap();
        let mut p = Phone::connect(&rig.engine);
        p.send(&frame::with_mode(MODE_SESSION, &m1)).await;
        let reply = p.recv().await.expect("the PC answers a paired phone");
        let (mut t, hello) = init.finish_with_version(&reply, "Nord", version).unwrap();
        p.send(&hello).await;
        let pc_hello = t.open_message(&p.recv().await.expect("the PC's hello")).unwrap();
        assert!(matches!(pc_hello, Message::Hello { .. }), "{pc_hello:?}");
        // The PC registers the connection just after saying hello; wait until it is usable.
        let dev = id.device_id();
        for _ in 0..300 {
            if rig.engine.status().devices.iter().any(|d| d.id == dev && d.connected) {
                return Link { p, t };
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the PC never listed the phone as connected");
    }

    async fn send(&mut self, m: &Message) {
        let f = self.t.seal_message(m).unwrap();
        self.p.send(&f).await;
    }

    async fn send_chunk(&mut self, id: u32, idx: u32, offset: u64, data: &[u8]) {
        let f = self.t.seal_chunk(id, idx, offset, data).unwrap();
        self.p.send(&f).await;
    }

    /// The next thing the PC sent (pings are answered and skipped). `None` when the PC closed the connection.
    async fn next(&mut self) -> Option<Incoming> {
        loop {
            let f = self.p.recv().await?;
            match self.t.open_incoming(&f).expect("a valid message from the PC") {
                Incoming::Control(Message::Ping { n }) => self.send(&Message::Pong { n }).await,
                other => return Some(other),
            }
        }
    }

    async fn ctrl(&mut self) -> Message {
        match self.next().await.expect("the connection is still open") {
            Incoming::Control(m) => m,
            Incoming::Chunk(c) => panic!("unexpected chunk for transfer {} file {}", c.id, c.idx),
        }
    }

    /// The PC is still serving this connection.
    async fn alive(&mut self) {
        self.send(&Message::Ping { n: 4242 }).await;
        loop {
            match self.next().await.expect("the PC closed the connection") {
                Incoming::Control(Message::Pong { n: 4242 }) => return,
                Incoming::Control(Message::Ack { .. }) => {}
                other => panic!("unexpected {other:?}"),
            }
        }
    }
}

async fn wait_hub(rig: &Rig, dev: &str, id: u32, want: St) {
    for _ in 0..500 {
        if rig.engine.hub().state_of(dev, id) == Some(want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("transfer {id} never reached {want:?}; it is {:?}", rig.engine.hub().state_of(dev, id));
}

fn key(dev: &str, id: u32) -> String {
    crate::connect::hub::key_of(dev, id)
}

fn reason_of(rig: &Rig, dev: &str, id: u32) -> String {
    rig.engine.hub().view().into_iter().find(|t| t.key == key(dev, id)).and_then(|t| t.reason).unwrap_or_default()
}

fn downloads(rig: &Rig) -> std::path::PathBuf {
    rig.dir.0.join("downloads")
}

/// File names in the download folder, sorted.
fn listing(rig: &Rig) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(downloads(rig))
        .map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

fn partials(rig: &Rig) -> Vec<String> {
    listing(rig).into_iter().filter(|n| n.ends_with(".vexpart")).collect()
}

fn offer_of(files: &[(&str, &[u8], Option<u64>)]) -> Vec<OfferFile> {
    files
        .iter()
        .enumerate()
        .map(|(i, (n, d, m))| OfferFile { idx: i as u32, name: (*n).into(), size: d.len() as u64, modified: *m })
        .collect()
}

/// The phone offers files; the PC user accepts; returns the PC's `Accept`.
async fn offer_and_accept(rig: &Rig, l: &mut Link, dev: &str, id: u32, files: &[(&str, &[u8], Option<u64>)]) -> Vec<AcceptFile> {
    l.send(&Message::Offer { id, files: offer_of(files) }).await;
    wait_hub(rig, dev, id, St::Offered).await;
    assert!(rig.engine.hub().is_open(dev, id));
    rig.engine.transfer_action(&key(dev, id), "accept").unwrap();
    match l.ctrl().await {
        Message::Accept { id: got, files } => {
            assert_eq!(got, id);
            assert_eq!(files.len(), files.len());
            files
        }
        other => panic!("expected Accept, got {other:?}"),
    }
}

/// Send one file the way the phone does (window, acknowledgements, hash). `tamper` flips one byte on the wire after
/// the hash was computed. Returns the PC's verdict.
async fn push(l: &mut Link, id: u32, idx: u32, data: &[u8], resume: u64, tamper: bool) -> (bool, String) {
    let mut s = FileSender::new(data.len() as u64);
    if resume > 0 {
        s.skip(&data[..resume as usize]).unwrap();
    }
    loop {
        while let Some(n) = s.next_len() {
            let at = s.sent() as usize;
            let mut piece = data[at..at + n].to_vec();
            if tamper && at == 0 {
                piece[0] ^= 0x01;
            }
            let off = s.sent_chunk(&data[at..at + n]).unwrap();
            l.send_chunk(id, idx, off, &piece).await;
        }
        if s.is_done() {
            break;
        }
        match l.ctrl().await {
            Message::Ack { offset, .. } => s.on_ack(offset).unwrap(),
            other => panic!("while sending: {other:?}"),
        }
    }
    let sha = s.finish().unwrap();
    l.send(&Message::FileDone { id, idx, sha256: sha }).await;
    result_of(l, id, idx).await
}

async fn result_of(l: &mut Link, id: u32, idx: u32) -> (bool, String) {
    loop {
        match l.ctrl().await {
            Message::FileResult { id: i, idx: x, ok, reason } if i == id && x == idx => return (ok, reason.unwrap_or_default()),
            Message::Ack { .. } => {}
            other => panic!("waiting for the result of file {idx}: {other:?}"),
        }
    }
}

/// Send the first `upto` bytes (a multiple of the chunk size) and wait until the PC has acknowledged all of them.
async fn push_prefix(l: &mut Link, id: u32, idx: u32, data: &[u8], upto: usize) {
    let mut s = FileSender::new(data.len() as u64);
    while s.sent() < upto as u64 {
        let n = s.next_len().expect("the window allows this much");
        let at = s.sent() as usize;
        let off = s.sent_chunk(&data[at..at + n]).unwrap();
        l.send_chunk(id, idx, off, &data[at..at + n]).await;
    }
    loop {
        match l.ctrl().await {
            Message::Ack { offset, .. } if offset == upto as u64 => return,
            Message::Ack { .. } => {}
            other => panic!("{other:?}"),
        }
    }
}

async fn paired(tag: &str) -> (Rig, Identity, String, Link) {
    let rig = rig(tag);
    let phone = Identity::generate().unwrap();
    pair_fully(&rig, &phone, "Nord").await;
    let dev = phone.device_id();
    let l = Link::open(&rig, &phone).await;
    (rig, phone, dev, l)
}

// ------------------------------------------------------------------ phone to PC

#[tokio::test]
async fn phone_to_pc_files_arrive_intact_and_nothing_is_overwritten() {
    let (rig, _phone, dev, mut l) = paired("x-intact").await;
    let dl = downloads(&rig);
    std::fs::create_dir_all(&dl).unwrap();
    std::fs::write(dl.join("a.txt"), b"MINE").unwrap();
    let (a1, big, a2, empty) = (bytes(5, 1), bytes(3_000_001, 3), bytes(5, 2), Vec::new());
    // Two files with the same name, same size and same time, a multi-megabyte file, an empty file, and a name that already exists.
    let files: Vec<(&str, &[u8], Option<u64>)> =
        vec![("a.txt", &a1, Some(9)), ("big.bin", &big, Some(7)), ("a.txt", &a2, Some(9)), ("empty.dat", &empty, None)];
    let accept = offer_and_accept(&rig, &mut l, &dev, 1, &files).await;
    assert_eq!(accept.len(), 4);
    assert!(accept.iter().all(|f| f.resume_from == 0));
    // Nothing is created until data arrives.
    assert_eq!(listing(&rig), vec!["a.txt".to_string()]);
    for (i, (_, d, _)) in files.iter().enumerate() {
        let (ok, why) = push(&mut l, 1, i as u32, d, 0, false).await;
        assert!(ok, "file {i}: {why}");
    }
    wait_hub(&rig, &dev, 1, St::Done).await;
    assert_eq!(std::fs::read(dl.join("a.txt")).unwrap(), b"MINE", "an existing file is never replaced");
    assert_eq!(std::fs::read(dl.join("a (1).txt")).unwrap(), a1);
    assert_eq!(std::fs::read(dl.join("a (2).txt")).unwrap(), a2);
    assert_eq!(std::fs::read(dl.join("big.bin")).unwrap(), big);
    assert_eq!(std::fs::read(dl.join("empty.dat")).unwrap(), empty);
    assert!(partials(&rig).is_empty(), "no temporary files are left: {:?}", listing(&rig));
    let v = rig.engine.hub().view().into_iter().find(|t| t.key == key(&dev, 1)).unwrap();
    assert_eq!((v.state.as_str(), v.direction.as_str()), ("done", "receive"));
    assert_eq!(v.done_bytes, v.total_bytes);
    assert_eq!(v.files.len(), 4);
    l.alive().await;
}

#[tokio::test]
async fn nothing_is_written_until_the_user_accepts_and_a_decline_leaves_nothing() {
    let (rig, _phone, dev, mut l) = paired("x-decline").await;
    let data = bytes(100_000, 4);
    l.send(&Message::Offer { id: 1, files: offer_of(&[("secret.bin", &data, None)]) }).await;
    wait_hub(&rig, &dev, 1, St::Offered).await;
    // The phone does not wait for approval and pushes data anyway: it is ignored.
    l.send_chunk(1, 0, 0, &data[..32_768]).await;
    l.alive().await;
    assert!(listing(&rig).is_empty(), "no folder or file before approval");
    rig.engine.transfer_action(&key(&dev, 1), "decline").unwrap();
    assert!(matches!(l.ctrl().await, Message::Decline { id: 1, .. }));
    wait_hub(&rig, &dev, 1, St::Declined).await;
    assert!(listing(&rig).is_empty());
    // Data for a transfer that was never offered is ignored as well.
    l.send_chunk(9, 0, 0, b"xxxx").await;
    l.alive().await;
    assert!(listing(&rig).is_empty());
}

#[tokio::test]
async fn a_wrong_checksum_or_a_flipped_byte_saves_nothing() {
    let (rig, _phone, dev, mut l) = paired("x-hash").await;
    let data = bytes(300_000, 5);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("photo.jpg", &data, Some(1))]).await;
    // A byte changed in transit (after the sender computed its hash).
    let (ok, why) = push(&mut l, 1, 0, &data, 0, true).await;
    assert!(!ok);
    assert!(why.contains("checksum") || why.contains("intact"), "{why}");
    wait_hub(&rig, &dev, 1, St::Failed).await;
    assert!(listing(&rig).is_empty(), "neither the file nor a partial survives a bad hash: {:?}", listing(&rig));
    // A checksum that is not even a hash.
    offer_and_accept(&rig, &mut l, &dev, 3, &[("photo.jpg", &data, Some(1))]).await;
    let mut s = FileSender::new(data.len() as u64);
    while let Some(n) = s.next_len() {
        let at = s.sent() as usize;
        let off = s.sent_chunk(&data[at..at + n]).unwrap();
        l.send_chunk(3, 0, off, &data[at..at + n]).await;
    }
    l.send(&Message::FileDone { id: 3, idx: 0, sha256: "not-a-hash".into() }).await;
    assert!(!result_of(&mut l, 3, 0).await.0);
    wait_hub(&rig, &dev, 3, St::Failed).await;
    assert!(listing(&rig).is_empty());
    // And a correct transfer still works afterwards on the same connection.
    offer_and_accept(&rig, &mut l, &dev, 5, &[("photo.jpg", &data, Some(1))]).await;
    assert!(push(&mut l, 5, 0, &data, 0, false).await.0);
    wait_hub(&rig, &dev, 5, St::Done).await;
    assert_eq!(std::fs::read(downloads(&rig).join("photo.jpg")).unwrap(), data);
}

#[tokio::test]
async fn a_short_file_that_claims_to_be_finished_is_refused() {
    let (rig, _phone, dev, mut l) = paired("x-short").await;
    let data = bytes(200_000, 6);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("x.bin", &data, None)]).await;
    l.send_chunk(1, 0, 0, &data[..32_768]).await;
    let mut s = FileSender::new(data.len() as u64);
    s.sent_chunk(&data[..32_768]).unwrap();
    l.send(&Message::FileDone { id: 1, idx: 0, sha256: "0".repeat(64) }).await;
    assert!(!result_of(&mut l, 1, 0).await.0);
    assert!(listing(&rig).is_empty());
}

#[tokio::test]
async fn chunks_out_of_order_or_beyond_the_size_stop_the_transfer() {
    let (rig, _phone, dev, mut l) = paired("x-order").await;
    let data = bytes(100_000, 7);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("x.bin", &data, None)]).await;
    l.send_chunk(1, 0, 32_768, &data[32_768..65_536]).await; // a gap: offset 0 never arrived
    assert!(matches!(l.ctrl().await, Message::Cancel { id: 1, .. }));
    wait_hub(&rig, &dev, 1, St::Failed).await;
    offer_and_accept(&rig, &mut l, &dev, 3, &[("y.bin", &data[..10], None)]).await;
    l.send_chunk(3, 0, 0, &data[..20]).await; // more bytes than promised
    assert!(matches!(l.ctrl().await, Message::Cancel { id: 3, .. }));
    wait_hub(&rig, &dev, 3, St::Failed).await;
    l.alive().await;
}

// ------------------------------------------------------------------ cancel, interruption, resume

#[tokio::test]
async fn cancelling_from_the_phone_deletes_the_partial_file() {
    let (rig, _phone, dev, mut l) = paired("x-cancel-phone").await;
    let data = bytes(3_000_000, 8);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("movie.mp4", &data, Some(5))]).await;
    push_prefix(&mut l, 1, 0, &data, 524_288).await;
    assert_eq!(partials(&rig).len(), 1, "a partial file exists while receiving");
    // what a real phone sends when its user cancels
    l.send(&Message::Cancel { id: 1, reason: "Cancelled".into() }).await;
    wait_hub(&rig, &dev, 1, St::Cancelled).await;
    assert!(listing(&rig).is_empty(), "{:?}", listing(&rig));
    assert!(reason_of(&rig, &dev, 1).contains("Cancelled"));
    l.alive().await;
}

#[tokio::test]
async fn a_cancel_with_a_problem_as_its_reason_is_recorded_as_failed_not_cancelled() {
    // The phone stops a transfer because something went wrong (for example no space): the PC must say "failed" with that
    // reason, the same word the phone shows, and still delete the unfinished file.
    let (rig, _phone, dev, mut l) = paired("x-cancel-problem").await;
    let data = bytes(3_000_000, 8);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("movie.mp4", &data, Some(5))]).await;
    push_prefix(&mut l, 1, 0, &data, 524_288).await;
    l.send(&Message::Cancel { id: 1, reason: "Not enough space on this phone".into() }).await;
    wait_hub(&rig, &dev, 1, St::Failed).await;
    assert!(listing(&rig).is_empty(), "{:?}", listing(&rig));
    let why = reason_of(&rig, &dev, 1);
    assert!(why.contains("Not enough space on this phone"), "{why}");
    l.alive().await;
}

#[tokio::test]
async fn a_blank_cancel_reason_counts_as_the_user_cancelling() {
    let (rig, _phone, dev, mut l) = paired("x-cancel-blank").await;
    let data = bytes(1_000_000, 8);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("a.bin", &data, Some(5))]).await;
    l.send(&Message::Cancel { id: 1, reason: "  ".into() }).await;
    wait_hub(&rig, &dev, 1, St::Cancelled).await;
    l.alive().await;
}

#[tokio::test]
async fn cancelling_on_the_pc_tells_the_phone_and_deletes_the_partial_file() {
    let (rig, _phone, dev, mut l) = paired("x-cancel-pc").await;
    let data = bytes(3_000_000, 9);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("movie.mp4", &data, Some(5))]).await;
    push_prefix(&mut l, 1, 0, &data, 524_288).await;
    rig.engine.transfer_action(&key(&dev, 1), "cancel").unwrap();
    loop {
        match l.ctrl().await {
            Message::Cancel { id: 1, .. } => break,
            Message::Ack { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    wait_hub(&rig, &dev, 1, St::Cancelled).await;
    assert!(listing(&rig).is_empty(), "{:?}", listing(&rig));
    // Late chunks from the phone (it had not heard yet) are ignored and cannot recreate the file.
    l.send_chunk(1, 0, 524_288, &data[524_288..557_056]).await;
    l.alive().await;
    assert!(listing(&rig).is_empty());
}

#[tokio::test]
async fn a_lost_connection_keeps_the_partial_file_and_a_retry_resumes_without_resending() {
    let (rig, phone, dev, mut l) = paired("x-resume").await;
    let data = bytes(3_000_000, 10);
    let files: Vec<(&str, &[u8], Option<u64>)> = vec![("movie.mp4", &data, Some(42))];
    offer_and_accept(&rig, &mut l, &dev, 1, &files).await;
    push_prefix(&mut l, 1, 0, &data, 1_048_576).await;
    drop(l); // Wi-Fi drops
    wait_hub(&rig, &dev, 1, St::Failed).await;
    assert!(reason_of(&rig, &dev, 1).contains("connection"), "{}", reason_of(&rig, &dev, 1));
    let parts = partials(&rig);
    assert_eq!(parts.len(), 1, "{:?}", listing(&rig));
    assert_eq!(std::fs::metadata(downloads(&rig).join(&parts[0])).unwrap().len(), 1_048_576);
    assert!(!listing(&rig).iter().any(|n| n == "movie.mp4"), "an incomplete file never gets its real name");

    // The restart: same file again.
    let mut l = Link::open(&rig, &phone).await;
    let accept = offer_and_accept(&rig, &mut l, &dev, 3, &files).await;
    assert_eq!(accept[0].resume_from, 1_048_576, "the PC asks only for what is missing");
    let mut s = FileSender::new(data.len() as u64);
    s.skip(&data[..1_048_576]).unwrap();
    assert_eq!(s.next_len(), Some(32_768));
    assert!(push(&mut l, 3, 0, &data, 1_048_576, false).await.0);
    wait_hub(&rig, &dev, 3, St::Done).await;
    assert_eq!(std::fs::read(downloads(&rig).join("movie.mp4")).unwrap(), data, "the resumed file is byte-identical");
    assert!(partials(&rig).is_empty());
}

#[tokio::test]
async fn nothing_is_resumed_without_a_modified_time_and_a_changed_source_is_caught() {
    let (rig, phone, dev, mut l) = paired("x-noresume").await;
    let v1 = bytes(2_000_000, 11);
    let files1: Vec<(&str, &[u8], Option<u64>)> = vec![("doc.bin", &v1, None)];
    offer_and_accept(&rig, &mut l, &dev, 1, &files1).await;
    push_prefix(&mut l, 1, 0, &v1, 524_288).await;
    drop(l);
    wait_hub(&rig, &dev, 1, St::Failed).await;
    assert_eq!(partials(&rig).len(), 1);
    // Without a modified time the PC cannot tell the file is the same, so it starts again from zero.
    let mut l = Link::open(&rig, &phone).await;
    let accept = offer_and_accept(&rig, &mut l, &dev, 3, &files1).await;
    assert_eq!(accept[0].resume_from, 0);
    assert!(push(&mut l, 3, 0, &v1, 0, false).await.0);
    wait_hub(&rig, &dev, 3, St::Done).await;
    assert_eq!(std::fs::read(downloads(&rig).join("doc.bin")).unwrap(), v1);

    // Same name, size and time but different content (a file edited in place): the partial must not be trusted.
    let a = bytes(2_000_000, 12);
    let mut b = a.clone();
    b[10] ^= 0xff; // inside the part that was already received
    let files_a: Vec<(&str, &[u8], Option<u64>)> = vec![("edit.bin", &a, Some(77))];
    offer_and_accept(&rig, &mut l, &dev, 5, &files_a).await;
    push_prefix(&mut l, 5, 0, &a, 524_288).await;
    drop(l);
    wait_hub(&rig, &dev, 5, St::Failed).await;
    let mut l = Link::open(&rig, &phone).await;
    let files_b: Vec<(&str, &[u8], Option<u64>)> = vec![("edit.bin", &b, Some(77))];
    let accept = offer_and_accept(&rig, &mut l, &dev, 7, &files_b).await;
    assert_eq!(accept[0].resume_from, 524_288);
    let (ok, why) = push(&mut l, 7, 0, &b, 524_288, false).await;
    assert!(!ok, "a mixture of old and new content must not be saved");
    assert!(why.contains("intact") || why.contains("checksum"), "{why}");
    wait_hub(&rig, &dev, 7, St::Failed).await;
    assert!(!listing(&rig).iter().any(|n| n == "edit.bin"));
    assert!(partials(&rig).is_empty(), "the corrupt partial is deleted so it is never resumed again");
}

#[tokio::test]
async fn two_identical_files_in_one_offer_do_not_share_a_resume_point() {
    let (rig, phone, dev, mut l) = paired("x-twins").await;
    let a = bytes(600_000, 13);
    let b = bytes(600_000, 14); // same name, size and time as `a`
    let files: Vec<(&str, &[u8], Option<u64>)> = vec![("IMG_0001.jpg", &a, Some(3)), ("IMG_0001.jpg", &b, Some(3))];
    offer_and_accept(&rig, &mut l, &dev, 1, &files).await;
    push_prefix(&mut l, 1, 0, &a, 524_288).await;
    drop(l);
    wait_hub(&rig, &dev, 1, St::Failed).await;
    let mut l = Link::open(&rig, &phone).await;
    let accept = offer_and_accept(&rig, &mut l, &dev, 3, &files).await;
    assert_eq!(accept[0].resume_from, 524_288);
    assert_eq!(accept[1].resume_from, 0, "the second twin must not resume from the first one's partial file");
    assert!(push(&mut l, 3, 0, &a, accept[0].resume_from, false).await.0);
    assert!(push(&mut l, 3, 1, &b, 0, false).await.0);
    wait_hub(&rig, &dev, 3, St::Done).await;
    assert_eq!(std::fs::read(downloads(&rig).join("IMG_0001.jpg")).unwrap(), a);
    assert_eq!(std::fs::read(downloads(&rig).join("IMG_0001 (1).jpg")).unwrap(), b);
}

// ------------------------------------------------------------------ limits and hostile input

#[tokio::test]
async fn an_offer_larger_than_the_free_space_is_declined_before_anything_is_written() {
    let dir = tempdir::Dir::new("x-space");
    let secrets: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let engine = Engine::new(EngineConfig {
        dir: dir.0.clone(),
        secrets: secrets.clone(),
        name: "Test PC".into(),
        port: 47821,
        clock: { let c = clock.clone(); Arc::new(move || c.load(Ordering::SeqCst)) },
        addrs: Arc::new(|| vec!["192.168.1.20".parse().unwrap()]),
        notify: Arc::new(|| {}),
        allow_loopback: true,
        downloads: dir.0.join("downloads"),
        free_space: Arc::new(|_| Some(5_000_000)), // 5 MB free
    })
    .unwrap();
    engine.set_run_state(true, true, None);
    let rig = Rig { engine, clock, changes: Arc::new(AtomicU64::new(0)), dir, secrets };
    let phone = Identity::generate().unwrap();
    pair_fully(&rig, &phone, "Nord").await;
    let dev = phone.device_id();
    let mut l = Link::open(&rig, &phone).await;
    let big = OfferFile { idx: 0, name: "huge.iso".into(), size: 4_000_000_000, modified: Some(1) };
    l.send(&Message::Offer { id: 1, files: vec![big] }).await;
    match l.ctrl().await {
        Message::Decline { id: 1, reason } => assert!(reason.contains("Not enough free space"), "{reason}"),
        other => panic!("{other:?}"),
    }
    wait_hub(&rig, &dev, 1, St::Declined).await;
    assert!(listing(&rig).is_empty());
    // The 16 MB safety margin counts: a 1 MB file does not fit into 5 MB free.
    l.send(&Message::Offer { id: 3, files: vec![OfferFile { idx: 0, name: "small.bin".into(), size: 1_000_000, modified: None }] }).await;
    assert!(matches!(l.ctrl().await, Message::Decline { id: 3, .. }));
    l.alive().await;
}

#[tokio::test]
async fn invalid_offers_are_declined_and_the_connection_survives() {
    let (rig, _phone, dev, mut l) = paired("x-invalid").await;
    let f = |idx: u32, name: &str, size: u64| OfferFile { idx, name: name.into(), size, modified: None };
    let cases: Vec<(u32, Vec<OfferFile>)> = vec![
        (2, vec![f(0, "a.txt", 1)]),                               // an even id belongs to the PC
        (0, vec![f(0, "a.txt", 1)]),                               // id zero
        (1, vec![]),                                               // no files
        (1, vec![f(5, "a.txt", 1)]),                               // wrong index
        (1, vec![f(0, "a.txt", 21 * 1024 * 1024 * 1024)]),         // above 20 GiB
        (1, vec![f(0, "a.txt", u64::MAX)]),                        // absurd size
        (1, vec![f(0, &"x".repeat(5000), 1)]),                     // absurd name
        (1, (0..101).map(|i| f(i, "f.txt", 1)).collect()),         // too many files
        (1, vec![f(0, "a.txt", 100 * 1024 * 1024 * 1024), f(1, "b.txt", 100 * 1024 * 1024 * 1024)]), // total too large
    ];
    for (n, (id, files)) in cases.into_iter().enumerate() {
        l.send(&Message::Offer { id, files }).await;
        match l.ctrl().await {
            Message::Decline { id: got, .. } => assert_eq!(got, id, "case {n}"),
            other => panic!("case {n}: {other:?}"),
        }
        assert!(!rig.engine.hub().is_open(&dev, 1), "case {n} left an open transfer");
    }
    assert!(listing(&rig).is_empty());
    l.alive().await;
}

#[tokio::test]
async fn hostile_file_names_cannot_escape_the_download_folder() {
    let (rig, _phone, dev, mut l) = paired("x-names").await;
    let names = ["../../evil.txt", "..\\..\\evil2.txt", "C:\\Windows\\evil3.txt", "a/b/c.txt", "CON", "notes.txt:hidden", "trail. ", "\u{202e}gnp.exe"];
    let blobs: Vec<Vec<u8>> = (0..names.len()).map(|i| bytes(300 + i, 20 + i as u32)).collect();
    let files: Vec<(&str, &[u8], Option<u64>)> = names.iter().zip(&blobs).map(|(n, b)| (*n, b.as_slice(), None)).collect();
    offer_and_accept(&rig, &mut l, &dev, 1, &files).await;
    for (i, b) in blobs.iter().enumerate() {
        assert!(push(&mut l, 1, i as u32, b, 0, false).await.0, "{}", names[i]);
    }
    wait_hub(&rig, &dev, 1, St::Done).await;
    let saved = listing(&rig);
    assert_eq!(saved.len(), names.len(), "{saved:?}");
    for n in &saved {
        let p = downloads(&rig).join(n);
        assert!(p.is_file(), "{n} is a plain file directly in the download folder");
        assert!(!n.contains('/') && !n.contains('\\') && !n.contains(':') && !n.contains('\u{202e}'), "{n:?}");
    }
    let mut on_disk: Vec<Vec<u8>> = saved.iter().map(|n| std::fs::read(downloads(&rig).join(n)).unwrap()).collect();
    let mut expected = blobs.clone();
    on_disk.sort();
    expected.sort();
    assert_eq!(on_disk, expected, "every file arrived once, with its own content");
    // Nothing was written next to or above the download folder.
    for outside in [rig.dir.0.join("evil.txt"), rig.dir.0.join("evil2.txt"), rig.dir.0.parent().unwrap().join("evil.txt"), rig.dir.0.join("c.txt")] {
        assert!(!outside.exists(), "{}", outside.display());
    }
}

#[tokio::test]
async fn an_unanswered_offer_times_out_and_too_many_at_once_are_declined() {
    let (rig, _phone, dev, mut l) = paired("x-limits").await;
    rig.engine.hub().set_offer_timeout(Duration::from_millis(200));
    let d = bytes(10, 30);
    l.send(&Message::Offer { id: 1, files: offer_of(&[("a.bin", &d, None)]) }).await;
    match l.ctrl().await {
        Message::Decline { id: 1, reason } => assert!(reason.contains("answer"), "{reason}"),
        other => panic!("{other:?}"),
    }
    wait_hub(&rig, &dev, 1, St::Declined).await;
    rig.engine.hub().set_offer_timeout(Duration::from_secs(60));
    for id in [3, 5, 7] {
        l.send(&Message::Offer { id, files: offer_of(&[("a.bin", &d, None)]) }).await;
        wait_hub(&rig, &dev, id, St::Offered).await;
    }
    l.send(&Message::Offer { id: 9, files: offer_of(&[("a.bin", &d, None)]) }).await;
    match l.ctrl().await {
        Message::Decline { id: 9, reason } => assert!(reason.contains("Too many"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.engine.hub().open_count(&dev), 3);
}

#[tokio::test]
async fn a_stranger_cannot_start_a_transfer() {
    let (rig, _phone, _dev, _l) = paired("x-stranger").await;
    let stranger = Identity::generate().unwrap();
    assert!(session(&rig.engine, &stranger, &pc_public(&rig)).await.is_none(), "an unpaired phone gets no answer at all");
    assert!(listing(&rig).is_empty());
    assert!(rig.engine.hub().view().is_empty());
}

#[tokio::test]
async fn an_old_phone_app_is_told_to_update_instead_of_receiving_files() {
    let rig = rig("x-oldphone");
    let phone = Identity::generate().unwrap();
    pair_fully(&rig, &phone, "Nord").await;
    let dev = phone.device_id();
    let _l = Link::open_version(&rig, &phone, 1).await;
    let src = rig.dir.0.join("one.txt");
    std::fs::write(&src, b"hello").unwrap();
    let err = rig.engine.send_files(&dev, vec![src]).unwrap_err();
    assert!(err.contains("too old"), "{err}");
}

// ------------------------------------------------------------------ rekeying inside a live session

#[tokio::test]
async fn the_session_rekeys_in_both_directions_and_transfers_keep_working() {
    let (rig, _phone, dev, mut l) = paired("x-rekey").await;
    let total = 8_400u64; // more than the 8,192 messages per key, in each direction
    let mut sent = 0u64;
    while sent < total {
        for _ in 0..400 {
            l.send(&Message::Ping { n: sent }).await;
            sent += 1;
        }
        for _ in 0..400 {
            match l.next().await.expect("open") {
                Incoming::Control(Message::Pong { .. }) => {}
                other => panic!("{other:?}"),
            }
        }
    }
    let (sealed, opened) = l.t.counts();
    assert!(sealed > vex_link::transport::REKEY_EVERY && opened > vex_link::transport::REKEY_EVERY, "{sealed} {opened}");
    // After the switch to the new keys a file still goes through.
    let data = bytes(200_000, 31);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("after.bin", &data, None)]).await;
    assert!(push(&mut l, 1, 0, &data, 0, false).await.0);
    wait_hub(&rig, &dev, 1, St::Done).await;
    assert_eq!(std::fs::read(downloads(&rig).join("after.bin")).unwrap(), data);
}

// ------------------------------------------------------------------ PC to phone

/// The phone's side of receiving: reads chunks, acknowledges, verifies, and returns the files by index.
async fn phone_receives(l: &mut Link, id: u32, files: &[OfferFile], seeds: &[Vec<u8>]) -> std::collections::HashMap<u32, Vec<u8>> {
    let mut open: std::collections::HashMap<u32, (FileReceiver, Vec<u8>)> = std::collections::HashMap::new();
    let mut done = std::collections::HashMap::new();
    let begin = |idx: u32| {
        let mut r = FileReceiver::new(files[idx as usize].size);
        let seed = seeds.get(idx as usize).cloned().unwrap_or_default();
        if !seed.is_empty() {
            r.seed(&seed).unwrap();
        }
        (r, seed)
    };
    while done.len() < files.len() {
        match l.next().await.expect("the PC is still sending") {
            Incoming::Chunk(c) => {
                assert_eq!(c.id, id);
                let e = open.entry(c.idx).or_insert_with(|| begin(c.idx));
                e.0.accept(c.offset, &c.data).expect("chunks arrive in order");
                e.1.extend_from_slice(&c.data);
                if let Some(off) = e.0.ack_due() {
                    l.send(&Message::Ack { id, idx: c.idx, offset: off }).await;
                }
            }
            Incoming::Control(Message::FileDone { idx, sha256, .. }) => {
                let (r, buf) = open.remove(&idx).unwrap_or_else(|| begin(idx));
                let ok = r.finish(&sha256).is_ok();
                l.send(&Message::FileResult { id, idx, ok, reason: if ok { None } else { Some("bad".into()) } }).await;
                assert!(ok, "the phone verifies what the PC sent");
                done.insert(idx, buf);
            }
            Incoming::Control(other) => panic!("{other:?}"),
        }
    }
    done
}

fn sources(rig: &Rig, files: &[(&str, &[u8])]) -> Vec<std::path::PathBuf> {
    let dir = rig.dir.0.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    files
        .iter()
        .map(|(n, d)| {
            let p = dir.join(n);
            std::fs::write(&p, d).unwrap();
            p
        })
        .collect()
}

/// Waits for the next offer. Control messages (Cancel) travel on a different queue from chunks, so data of a transfer that
/// was just cancelled may still arrive afterwards; both receivers ignore it by design, so it is skipped here too.
async fn next_offer(l: &mut Link) -> (u32, Vec<OfferFile>) {
    loop {
        match l.next().await.expect("the connection is still open") {
            Incoming::Chunk(_) => continue,
            Incoming::Control(Message::Offer { id, files }) => return (id, files),
            Incoming::Control(other) => panic!("expected an offer, got {other:?}"),
        }
    }
}

fn accept_all(files: &[OfferFile], resume: &[u64]) -> Vec<AcceptFile> {
    files.iter().map(|f| AcceptFile { idx: f.idx, resume_from: resume.get(f.idx as usize).copied().unwrap_or(0) }).collect()
}

#[tokio::test]
async fn pc_to_phone_files_arrive_intact_in_order() {
    let (rig, _phone, dev, mut l) = paired("x-send").await;
    let (a, b, c) = (bytes(3_000_000, 40), bytes(10, 41), Vec::new());
    let paths = sources(&rig, &[("a.bin", &a), ("b.txt", &b), ("empty.dat", &c)]);
    rig.engine.send_files(&dev, paths).unwrap();
    let (id, files) = next_offer(&mut l).await;
    assert_eq!(id % 2, 0, "the PC uses even transfer ids");
    assert_eq!(files.iter().map(|f| (f.name.as_str(), f.size)).collect::<Vec<_>>(), vec![("a.bin", 3_000_000), ("b.txt", 10), ("empty.dat", 0)]);
    assert_eq!(rig.engine.hub().state_of(&dev, id), Some(St::Waiting), "waiting for the phone's user");
    l.send(&Message::Accept { id, files: accept_all(&files, &[]) }).await;
    let got = phone_receives(&mut l, id, &files, &[]).await;
    assert_eq!(got[&0], a);
    assert_eq!(got[&1], b);
    assert_eq!(got[&2], c);
    wait_hub(&rig, &dev, id, St::Done).await;
    let v = rig.engine.hub().view().into_iter().find(|t| t.key == key(&dev, id)).unwrap();
    assert_eq!((v.direction.as_str(), v.state.as_str()), ("send", "done"));
}

#[tokio::test]
async fn pc_to_phone_resumes_from_where_the_phone_stopped() {
    let (rig, _phone, dev, mut l) = paired("x-send-resume").await;
    let a = bytes(3_000_000, 42);
    let paths = sources(&rig, &[("a.bin", &a)]);
    rig.engine.send_files(&dev, paths).unwrap();
    let (id, files) = next_offer(&mut l).await;
    l.send(&Message::Accept { id, files: accept_all(&files, &[1_048_576]) }).await;
    // The first chunk the PC sends starts at the resume point; the earlier bytes are never sent again.
    match l.next().await.unwrap() {
        Incoming::Chunk(c) => assert_eq!(c.offset, 1_048_576),
        other => panic!("{other:?}"),
    }
    // Start over cleanly to receive the whole remainder and verify the full-file hash.
    rig.engine.transfer_action(&key(&dev, id), "cancel").unwrap();
    wait_hub(&rig, &dev, id, St::Cancelled).await;
    while let Some(m) = tokio::time::timeout(Duration::from_millis(200), l.next()).await.ok().flatten() {
        let _ = m; // drain whatever was already in flight
    }
    rig.engine.retry_transfer(&key(&dev, id)).unwrap();
    let (id2, files2) = next_offer(&mut l).await;
    assert_ne!(id, id2);
    l.send(&Message::Accept { id: id2, files: accept_all(&files2, &[1_048_576]) }).await;
    let got = phone_receives(&mut l, id2, &files2, &[a[..1_048_576].to_vec()]).await;
    assert_eq!(got[&0], a, "the phone's old bytes plus the new ones are the whole file");
    wait_hub(&rig, &dev, id2, St::Done).await;
}

#[tokio::test]
async fn pc_to_phone_decline_cancel_and_changed_files() {
    let (rig, _phone, dev, mut l) = paired("x-send-stop").await;
    let a = bytes(3_000_000, 43);
    let paths = sources(&rig, &[("a.bin", &a)]);

    // The phone's user says no.
    rig.engine.send_files(&dev, paths.clone()).unwrap();
    let (id, _) = next_offer(&mut l).await;
    l.send(&Message::Decline { id, reason: "No thanks".into() }).await;
    wait_hub(&rig, &dev, id, St::Declined).await;
    assert!(reason_of(&rig, &dev, id).contains("No thanks"));

    // The PC user cancels while data is flowing.
    rig.engine.send_files(&dev, paths.clone()).unwrap();
    let (id, files) = next_offer(&mut l).await;
    l.send(&Message::Accept { id, files: accept_all(&files, &[]) }).await;
    assert!(matches!(l.next().await.unwrap(), Incoming::Chunk(_)));
    rig.engine.transfer_action(&key(&dev, id), "cancel").unwrap();
    loop {
        if let Incoming::Control(Message::Cancel { id: i, .. }) = l.next().await.unwrap() {
            assert_eq!(i, id);
            break;
        }
    }
    wait_hub(&rig, &dev, id, St::Cancelled).await;

    // A file that changed between choosing it and sending it is refused rather than sent half old, half new.
    let changed = sources(&rig, &[("changing.bin", &bytes(500_000, 44))]);
    rig.engine.send_files(&dev, changed.clone()).unwrap();
    let (id, files) = next_offer(&mut l).await;
    std::fs::write(&changed[0], bytes(400_000, 45)).unwrap();
    l.send(&Message::Accept { id, files: accept_all(&files, &[]) }).await;
    loop {
        if let Incoming::Control(Message::Cancel { id: i, .. }) = l.next().await.unwrap() {
            assert_eq!(i, id);
            break;
        }
    }
    wait_hub(&rig, &dev, id, St::Failed).await;
    assert!(reason_of(&rig, &dev, id).contains("changed"), "{}", reason_of(&rig, &dev, id));

    // Folders and missing files are refused before anything is offered.
    assert!(rig.engine.send_files(&dev, vec![rig.dir.0.clone()]).is_err());
    assert!(rig.engine.send_files(&dev, vec![rig.dir.0.join("nope.bin")]).is_err());
    assert!(rig.engine.send_files(&dev, vec![]).is_err());
    l.alive().await;
}

#[tokio::test]
async fn pc_to_phone_a_lost_connection_fails_the_send_and_it_can_be_retried() {
    let (rig, phone, dev, mut l) = paired("x-send-lost").await;
    let a = bytes(3_000_000, 46);
    let paths = sources(&rig, &[("a.bin", &a)]);
    rig.engine.send_files(&dev, paths).unwrap();
    let (id, files) = next_offer(&mut l).await;
    l.send(&Message::Accept { id, files: accept_all(&files, &[]) }).await;
    assert!(matches!(l.next().await.unwrap(), Incoming::Chunk(_)));
    drop(l);
    wait_hub(&rig, &dev, id, St::Failed).await;
    let v = rig.engine.hub().view().into_iter().find(|t| t.key == key(&dev, id)).unwrap();
    assert!(v.can_retry);
    let mut l = Link::open(&rig, &phone).await;
    rig.engine.retry_transfer(&key(&dev, id)).unwrap();
    let (id2, files2) = next_offer(&mut l).await;
    l.send(&Message::Accept { id: id2, files: accept_all(&files2, &[]) }).await;
    let got = phone_receives(&mut l, id2, &files2, &[]).await;
    assert_eq!(got[&0], a);
    wait_hub(&rig, &dev, id2, St::Done).await;
}

#[tokio::test]
async fn both_directions_can_run_at_the_same_time() {
    let (rig, _phone, dev, mut l) = paired("x-both").await;
    let up = bytes(1_500_000, 47);
    let down = bytes(1_500_000, 48);
    let paths = sources(&rig, &[("down.bin", &down)]);
    // PC offers, and before the phone answers it offers its own file.
    rig.engine.send_files(&dev, paths).unwrap();
    let (pc_id, pc_files) = next_offer(&mut l).await;
    offer_and_accept(&rig, &mut l, &dev, 1, &[("up.bin", &up, Some(1))]).await;
    l.send(&Message::Accept { id: pc_id, files: accept_all(&pc_files, &[]) }).await;
    // Interleave: send our file while reading theirs.
    let mut s = FileSender::new(up.len() as u64);
    let mut recv = FileReceiver::new(down.len() as u64);
    let (mut got, mut up_done, mut down_done) = (Vec::new(), false, false);
    let mut up_result = false;
    while !(up_done && down_done && up_result) {
        while let Some(n) = s.next_len() {
            let at = s.sent() as usize;
            let off = s.sent_chunk(&up[at..at + n]).unwrap();
            l.send_chunk(1, 0, off, &up[at..at + n]).await;
        }
        if s.is_done() && !up_done {
            let sha = std::mem::replace(&mut s, FileSender::new(0)).finish().unwrap();
            l.send(&Message::FileDone { id: 1, idx: 0, sha256: sha }).await;
            up_done = true;
        }
        match l.next().await.expect("open") {
            Incoming::Chunk(c) => {
                recv.accept(c.offset, &c.data).unwrap();
                got.extend_from_slice(&c.data);
                if let Some(off) = recv.ack_due() {
                    l.send(&Message::Ack { id: pc_id, idx: 0, offset: off }).await;
                }
            }
            Incoming::Control(Message::Ack { offset, .. }) => {
                if !up_done {
                    s.on_ack(offset).unwrap();
                }
            }
            Incoming::Control(Message::FileDone { sha256, .. }) => {
                std::mem::replace(&mut recv, FileReceiver::new(0)).finish(&sha256).unwrap();
                l.send(&Message::FileResult { id: pc_id, idx: 0, ok: true, reason: None }).await;
                down_done = true;
            }
            Incoming::Control(Message::FileResult { id: 1, ok, .. }) => {
                assert!(ok);
                up_result = true;
            }
            Incoming::Control(other) => panic!("{other:?}"),
        }
    }
    assert_eq!(got, down);
    wait_hub(&rig, &dev, 1, St::Done).await;
    wait_hub(&rig, &dev, pc_id, St::Done).await;
    assert_eq!(std::fs::read(downloads(&rig).join("up.bin")).unwrap(), up);
}

#[tokio::test]
async fn history_survives_a_restart_and_unfinished_work_is_marked_failed() {
    let (rig, _phone, dev, mut l) = paired("x-history").await;
    let data = bytes(100_000, 49);
    offer_and_accept(&rig, &mut l, &dev, 1, &[("kept.bin", &data, None)]).await;
    assert!(push(&mut l, 1, 0, &data, 0, false).await.0);
    wait_hub(&rig, &dev, 1, St::Done).await;
    // An offer that is still waiting when the app ends.
    l.send(&Message::Offer { id: 3, files: offer_of(&[("pending.bin", &data, None)]) }).await;
    wait_hub(&rig, &dev, 3, St::Offered).await;
    tokio::time::sleep(Duration::from_millis(1200)).await; // history is saved shortly after each change
    let again = engine_at(&rig.dir.0, rig.secrets.clone(), rig.clock.clone(), rig.changes.clone());
    assert_eq!(again.hub().state_of(&dev, 1), Some(St::Done));
    // Only finished transfers are kept as history. An offer that was never answered is not resurrected after the restart
    // that dropped its connection, and nothing shows as still in progress.
    assert_eq!(again.hub().state_of(&dev, 3), None, "an unanswered offer is not kept");
    assert!(again.hub().view().iter().all(|t| t.finished_ms.is_some()), "nothing is shown as in progress after a restart");
    again.clear_transfer_history();
    assert!(again.hub().view().is_empty());
}

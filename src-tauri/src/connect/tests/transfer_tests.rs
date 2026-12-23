//! File-transfer integration tests: a Rust "phone" speaks the real VEX Link transfer protocol to the real engine over an
//! in-memory stream, with real files in a temp folder.

use super::*;
use sha2::{Digest, Sha256};
use vex_link::{
    session::SessionInitiator,
    transfer::{
        chunk::Incoming,
        offer::OfferFile,
        receiver::FileReceiver,
        sender::FileSender,
    },
    transport::Transport,
};

struct Link {
    p: Phone,
    t: Transport,
    device_id: String,
}

impl Link {
    async fn send_msg(&mut self, m: Message) {
        let f = self.t.seal_message(&m).unwrap();
        self.p.send(&f).await;
    }
    async fn send_chunk(&mut self, id: u32, idx: u32, offset: u64, data: &[u8]) {
        let f = self.t.seal_chunk(id, idx, offset, data).unwrap();
        self.p.send(&f).await;
    }
    /// The next message from the PC, skipping pings. None when the PC closed the connection.
    async fn next(&mut self) -> Option<Incoming> {
        loop {
            let f = self.p.recv().await?;
            match self.t.open_incoming(&f).unwrap() {
                Incoming::Control(Message::Ping { n }) => self.send_msg(Message::Pong { n }).await,
                other => return Some(other),
            }
        }
    }
    async fn next_msg(&mut self) -> Message {
        match self.next().await.expect("the PC closed the connection") {
            Incoming::Control(m) => m,
            Incoming::Chunk(_) => panic!("unexpected chunk"),
        }
    }
}

/// Pairs a phone and opens a session (session version 2, so transfers are allowed).
async fn linked(r: &Rig) -> Link {
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    link_for(r, &phone).await
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn data(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed).wrapping_add((i >> 8) as u8)).collect()
}

fn offer_of(name: &str, bytes: &[u8]) -> Vec<OfferFile> {
    vec![OfferFile { idx: 0, name: name.into(), size: bytes.len() as u64, modified: Some(1_700_000_000_000) }]
}

fn key(l: &Link, id: u32) -> String {
    format!("{}:{id}", l.device_id)
}

async fn wait_state(r: &Rig, key: &str, want: &str) {
    for _ in 0..200 {
        if r.engine.status().transfers.iter().any(|t| t.key == key && t.state == want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    let seen: Vec<_> = r.engine.status().transfers.iter().map(|t| (t.key.clone(), t.state.clone(), t.reason.clone())).collect();
    panic!("transfer {key} never reached {want}; saw {seen:?}");
}

fn downloads(r: &Rig) -> std::path::PathBuf {
    r.dir.join("downloads")
}

fn listing(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Phone sends one file: offer, wait for the PC user's answer, stream chunks with flow control, FileDone.
/// Returns the verdict message for the file, or the PC's refusal.
async fn phone_sends(r: &Rig, l: &mut Link, id: u32, name: &str, bytes: &[u8], approve: bool) -> Result<Message, Message> {
    l.send_msg(Message::Offer { id, files: offer_of(name, bytes) }).await;
    wait_state(r, &key(l, id), "offered").await;
    if !approve {
        r.engine.transfer_action(&key(l, id), "decline").unwrap();
        return Err(l.next_msg().await);
    }
    r.engine.transfer_action(&key(l, id), "accept").unwrap();
    let resume = match l.next_msg().await {
        Message::Accept { files, .. } => files[0].resume_from,
        other => return Err(other),
    };
    stream_file(l, id, 0, bytes, resume).await;
    loop {
        match l.next_msg().await {
            m @ Message::FileResult { .. } => return Ok(m),
            Message::Ack { .. } => {}
            other => return Err(other),
        }
    }
}

/// Sends the bytes from `resume`, obeying the window, then `FileDone` with the real hash.
async fn stream_file(l: &mut Link, id: u32, idx: u32, bytes: &[u8], resume: u64) {
    let mut s = FileSender::new(bytes.len() as u64);
    s.skip(&bytes[..resume as usize]).unwrap();
    let mut pos = resume as usize;
    loop {
        while let Some(n) = s.next_len() {
            let at = s.sent_chunk(&bytes[pos..pos + n]).unwrap();
            l.send_chunk(id, idx, at, &bytes[pos..pos + n]).await;
            pos += n;
        }
        if s.is_done() {
            break;
        }
        match l.next_msg().await {
            Message::Ack { offset, .. } => s.on_ack(offset).unwrap(),
            other => panic!("expected an Ack, got {other:?}"),
        }
    }
    l.send_msg(Message::FileDone { id, idx, sha256: s.finish().unwrap() }).await;
}

fn ok(m: &Message) -> bool {
    matches!(m, Message::FileResult { ok: true, .. })
}

// ============================================================ phone -> PC

#[tokio::test]
async fn phone_to_pc_small_file_is_saved_verified_and_listed() {
    let r = rig("x-small");
    let mut l = linked(&r).await;
    let bytes = data(70_000, 1);
    let verdict = phone_sends(&r, &mut l, 1, "photo.jpg", &bytes, true).await.unwrap();
    assert!(ok(&verdict));
    wait_state(&r, &key(&l, 1), "done").await;
    assert_eq!(std::fs::read(downloads(&r).join("photo.jpg")).unwrap(), bytes);
    assert_eq!(listing(&downloads(&r)), vec!["photo.jpg"], "no partial file is left behind");
    let t = r.engine.status().transfers.into_iter().find(|t| t.key == key(&l, 1)).unwrap();
    assert_eq!((t.direction.as_str(), t.total_bytes, t.done_bytes), ("receive", 70_000, 70_000));
    assert!(t.folder.is_some());
}

#[tokio::test]
async fn an_empty_file_and_several_files_in_one_offer() {
    let r = rig("x-multi");
    let mut l = linked(&r).await;
    let files = [("a.txt", data(5_000, 2)), ("empty.bin", vec![]), ("c.bin", data(100_000, 3))];
    let offer: Vec<OfferFile> = files.iter().enumerate().map(|(i, (n, b))| OfferFile { idx: i as u32, name: (*n).into(), size: b.len() as u64, modified: Some(5) }).collect();
    l.send_msg(Message::Offer { id: 1, files: offer }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
    assert!(matches!(l.next_msg().await, Message::Accept { .. }));
    for (i, (_, b)) in files.iter().enumerate() {
        stream_file(&mut l, 1, i as u32, b, 0).await;
        loop {
            match l.next_msg().await {
                m @ Message::FileResult { .. } => {
                    assert!(ok(&m), "file {i}");
                    break;
                }
                Message::Ack { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }
    wait_state(&r, &key(&l, 1), "done").await;
    for (n, b) in &files {
        assert_eq!(&std::fs::read(downloads(&r).join(n)).unwrap(), b, "{n}");
    }
}

#[tokio::test]
async fn a_large_file_streams_and_matches_bit_for_bit() {
    let r = rig("x-large");
    let mut l = linked(&r).await;
    let bytes = data(24 * 1024 * 1024 + 123, 9);
    let verdict = phone_sends(&r, &mut l, 1, "video.mp4", &bytes, true).await.unwrap();
    assert!(ok(&verdict));
    let got = std::fs::read(downloads(&r).join("video.mp4")).unwrap();
    assert_eq!(got.len(), bytes.len());
    assert_eq!(sha(&got), sha(&bytes));
}

#[tokio::test]
async fn existing_files_are_never_overwritten() {
    let r = rig("x-dup");
    std::fs::create_dir_all(downloads(&r)).unwrap();
    std::fs::write(downloads(&r).join("report.pdf"), b"the original").unwrap();
    let mut l = linked(&r).await;
    let a = data(3_000, 4);
    let b = data(4_000, 5);
    assert!(ok(&phone_sends(&r, &mut l, 1, "report.pdf", &a, true).await.unwrap()));
    assert!(ok(&phone_sends(&r, &mut l, 3, "report.pdf", &b, true).await.unwrap()));
    assert_eq!(std::fs::read(downloads(&r).join("report.pdf")).unwrap(), b"the original");
    assert_eq!(std::fs::read(downloads(&r).join("report (1).pdf")).unwrap(), a);
    assert_eq!(std::fs::read(downloads(&r).join("report (2).pdf")).unwrap(), b);
}

#[tokio::test]
async fn hostile_names_cannot_leave_the_folder_or_use_device_names() {
    let r = rig("x-names");
    let mut l = linked(&r).await;
    let b = data(100, 6);
    for (i, bad) in ["..\\..\\evil.exe", "../../etc/passwd", "C:\\Windows\\System32\\drivers\\x.sys", "CON", "a:b.txt", "name.\u{202e}txt"].iter().enumerate() {
        assert!(ok(&phone_sends(&r, &mut l, 1 + 2 * i as u32, bad, &b, true).await.unwrap()), "{bad}");
    }
    let outside = r.dir.join("evil.exe");
    assert!(!outside.exists() && !r.dir.parent().unwrap().join("evil.exe").exists());
    for name in listing(&downloads(&r)) {
        assert!(!name.contains(['\\', '/', ':', '\u{202e}']), "{name}");
        assert!(!name.eq_ignore_ascii_case("con"), "{name}");
    }
    assert_eq!(listing(&downloads(&r)).len(), 6);
    assert!(listing(&downloads(&r)).contains(&"evil.exe".to_string()));
}

#[tokio::test]
async fn a_hash_mismatch_saves_nothing() {
    let r = rig("x-hash");
    let mut l = linked(&r).await;
    let bytes = data(50_000, 7);
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &bytes) }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
    assert!(matches!(l.next_msg().await, Message::Accept { .. }));
    // Send corrupted bytes but the hash of the real ones.
    let mut bad = bytes.clone();
    bad[1234] ^= 0xFF;
    let mut s = FileSender::new(bytes.len() as u64);
    let mut pos = 0;
    while let Some(n) = s.next_len() {
        let at = s.sent_chunk(&bad[pos..pos + n]).unwrap();
        l.send_chunk(1, 0, at, &bad[pos..pos + n]).await;
        pos += n;
    }
    l.send_msg(Message::FileDone { id: 1, idx: 0, sha256: sha(&bytes) }).await;
    loop {
        match l.next_msg().await {
            Message::FileResult { ok, reason, .. } => {
                assert!(!ok);
                assert!(reason.unwrap().contains("checksum"));
                break;
            }
            Message::Ack { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    wait_state(&r, &key(&l, 1), "failed").await;
    assert!(listing(&downloads(&r)).is_empty(), "neither the file nor a partial: {:?}", listing(&downloads(&r)));
}

#[tokio::test]
async fn a_malformed_checksum_is_refused() {
    let r = rig("x-badhash");
    let mut l = linked(&r).await;
    let bytes = data(1_000, 8);
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &bytes) }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
    l.next_msg().await;
    l.send_chunk(1, 0, 0, &bytes).await;
    l.send_msg(Message::FileDone { id: 1, idx: 0, sha256: "not-hex".into() }).await;
    loop {
        match l.next_msg().await {
            Message::FileResult { ok, .. } => {
                assert!(!ok);
                break;
            }
            Message::Ack { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    assert!(listing(&downloads(&r)).is_empty());
}

#[tokio::test]
async fn declining_keeps_the_disk_untouched() {
    let r = rig("x-decline");
    let mut l = linked(&r).await;
    let refused = phone_sends(&r, &mut l, 1, "x.bin", &data(10, 1), false).await.unwrap_err();
    assert!(matches!(refused, Message::Decline { id: 1, .. }));
    wait_state(&r, &key(&l, 1), "declined").await;
    assert!(listing(&downloads(&r)).is_empty());
}

#[tokio::test]
async fn an_unanswered_offer_times_out() {
    let r = rig("x-timeout");
    r.engine.hub().set_offer_timeout(Duration::from_millis(150));
    let mut l = linked(&r).await;
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &data(10, 1)) }).await;
    assert!(matches!(l.next_msg().await, Message::Decline { id: 1, .. }));
    wait_state(&r, &key(&l, 1), "declined").await;
    // A late "accept" from the PC user does nothing.
    let _ = r.engine.transfer_action(&key(&l, 1), "accept");
    assert!(listing(&downloads(&r)).is_empty());
}

#[tokio::test]
async fn invalid_offers_are_declined_and_never_listed() {
    let r = rig("x-invalid");
    let mut l = linked(&r).await;
    let one = |idx: u32, size: u64| vec![OfferFile { idx, name: "a".into(), size, modified: None }];
    let bad: Vec<(u32, Vec<OfferFile>)> = vec![
        (2, one(0, 1)),                          // an even id belongs to the PC
        (0, one(0, 1)),                          // id 0
        (1, vec![]),                             // nothing offered
        (3, one(1, 1)),                          // indices must start at 0
        (5, one(0, 21 * 1024 * 1024 * 1024)),    // larger than 20 GiB
        (7, (0..101).map(|i| OfferFile { idx: i, name: "a".into(), size: 1, modified: None }).collect()),
    ];
    for (id, files) in bad {
        l.send_msg(Message::Offer { id, files }).await;
        assert!(matches!(l.next_msg().await, Message::Decline { .. }), "id {id}");
    }
    assert!(r.engine.status().transfers.is_empty());
}

#[tokio::test]
async fn not_enough_disk_space_declines_before_any_data_moves() {
    let r = rig_with_space(tmp("x-space"), Arc::new(MemoryStore::default()), Arc::new(AtomicU64::new(10_000)), Arc::new(|_| Some(1024 * 1024)));
    let mut l = linked(&r).await;
    l.send_msg(Message::Offer { id: 1, files: offer_of("big.bin", &vec![0u8; 100 * 1024 * 1024]) }).await;
    let Message::Decline { reason, .. } = l.next_msg().await else { panic!("expected a decline") };
    assert!(reason.contains("free space"), "{reason}");
    wait_state(&r, &key(&l, 1), "declined").await;
}

#[tokio::test]
async fn at_most_three_transfers_per_phone_at_once() {
    let r = rig("x-limit");
    let mut l = linked(&r).await;
    for id in [1u32, 3, 5] {
        l.send_msg(Message::Offer { id, files: offer_of("f", &data(10, 1)) }).await;
        wait_state(&r, &key(&l, id), "offered").await;
    }
    l.send_msg(Message::Offer { id: 7, files: offer_of("f", &data(10, 1)) }).await;
    let Message::Decline { reason, .. } = l.next_msg().await else { panic!() };
    assert!(reason.contains("Too many"), "{reason}");
}

#[tokio::test]
async fn chunks_for_a_transfer_nobody_accepted_are_ignored() {
    let r = rig("x-rogue");
    let mut l = linked(&r).await;
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &data(100, 1)) }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    // Data before the PC user said yes, and for an id that was never offered, must go nowhere.
    l.send_chunk(1, 0, 0, &data(100, 1)).await;
    l.send_chunk(9, 0, 0, b"hello").await;
    settle().await;
    assert!(listing(&downloads(&r)).is_empty());
    assert_eq!(r.engine.status().transfers.iter().find(|t| t.key == key(&l, 1)).unwrap().state, "offered");
}

#[tokio::test]
async fn out_of_order_data_fails_the_transfer_and_tells_the_phone() {
    let r = rig("x-order");
    let mut l = linked(&r).await;
    let bytes = data(100_000, 1);
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &bytes) }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
    l.next_msg().await;
    l.send_chunk(1, 0, 4096, &bytes[4096..8192]).await; // skips the start
    assert!(matches!(l.next_msg().await, Message::Cancel { id: 1, .. }));
    wait_state(&r, &key(&l, 1), "failed").await;
}

#[tokio::test]
async fn cancelling_on_the_pc_stops_the_phone_and_removes_the_partial() {
    let r = rig("x-cancel");
    let mut l = linked(&r).await;
    let bytes = data(600_000, 1);
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &bytes) }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
    l.next_msg().await;
    l.send_chunk(1, 0, 0, &bytes[..32768]).await;
    settle().await;
    assert!(listing(&downloads(&r)).iter().any(|n| n.ends_with(".vexpart")), "a partial file exists while receiving");
    r.engine.transfer_action(&key(&l, 1), "cancel").unwrap();
    loop {
        if let Message::Cancel { id: 1, .. } = l.next_msg().await {
            break;
        }
    }
    wait_state(&r, &key(&l, 1), "cancelled").await;
    assert!(listing(&downloads(&r)).is_empty(), "{:?}", listing(&downloads(&r)));
}

#[tokio::test]
async fn cancelling_on_the_phone_removes_the_partial() {
    let r = rig("x-cancel2");
    let mut l = linked(&r).await;
    let bytes = data(300_000, 1);
    l.send_msg(Message::Offer { id: 1, files: offer_of("x.bin", &bytes) }).await;
    wait_state(&r, &key(&l, 1), "offered").await;
    r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
    l.next_msg().await;
    l.send_chunk(1, 0, 0, &bytes[..32768]).await;
    l.send_chunk(1, 0, 32768, &bytes[32768..65536]).await;
    l.send_msg(Message::Cancel { id: 1, reason: "Cancelled".into() }).await;
    wait_state(&r, &key(&l, 1), "cancelled").await;
    assert!(listing(&downloads(&r)).is_empty());
}

#[tokio::test]
async fn an_interrupted_download_resumes_and_still_verifies_the_whole_file() {
    let r = rig("x-resume");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let bytes = data(700_000, 11);
    // First attempt: 5 chunks, then the connection drops.
    {
        let mut l = link_for(&r, &phone).await;
        l.send_msg(Message::Offer { id: 1, files: offer_of("movie.mkv", &bytes) }).await;
        wait_state(&r, &key(&l, 1), "offered").await;
        r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
        l.next_msg().await;
        for i in 0..5usize {
            l.send_chunk(1, 0, (i * 32768) as u64, &bytes[i * 32768..(i + 1) * 32768]).await;
        }
        settle().await;
    } // dropped: Wi-Fi gone
    settle().await;
    settle().await;
    let part = listing(&downloads(&r));
    assert_eq!(part.len(), 1, "{part:?}");
    assert!(part[0].ends_with(".vexpart"), "{part:?}");
    let t = r.engine.status().transfers.into_iter().find(|t| t.state == "failed").expect("the interrupted transfer is marked failed");
    assert!(t.reason.unwrap().contains("Try again"));
    // Second attempt: the same file is offered again and the PC reports how much it already has.
    let mut l = link_for(&r, &phone).await;
    l.send_msg(Message::Offer { id: 3, files: offer_of("movie.mkv", &bytes) }).await;
    wait_state(&r, &key(&l, 3), "offered").await;
    r.engine.transfer_action(&key(&l, 3), "accept").unwrap();
    let Message::Accept { files, .. } = l.next_msg().await else { panic!() };
    let have = files[0].resume_from;
    assert!(have > 0 && have <= 5 * 32768, "resume_from {have}");
    stream_file(&mut l, 3, 0, &bytes, have).await;
    loop {
        match l.next_msg().await {
            m @ Message::FileResult { .. } => {
                assert!(ok(&m));
                break;
            }
            Message::Ack { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(sha(&std::fs::read(downloads(&r).join("movie.mkv")).unwrap()), sha(&bytes));
    assert_eq!(listing(&downloads(&r)), vec!["movie.mkv"]);
}

#[tokio::test]
async fn a_changed_source_file_does_not_resume_from_a_stale_partial() {
    let r = rig("x-stale");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let bytes = data(200_000, 12);
    {
        let mut l = link_for(&r, &phone).await;
        l.send_msg(Message::Offer { id: 1, files: offer_of("doc.bin", &bytes) }).await;
        wait_state(&r, &key(&l, 1), "offered").await;
        r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
        l.next_msg().await;
        l.send_chunk(1, 0, 0, &bytes[..32768]).await;
        settle().await;
    }
    settle().await;
    settle().await;
    // The file was edited on the phone: same name and size, different modified time -> a different partial key.
    let mut l = link_for(&r, &phone).await;
    let mut offer = offer_of("doc.bin", &bytes);
    offer[0].modified = Some(1_700_000_999_999);
    l.send_msg(Message::Offer { id: 3, files: offer }).await;
    wait_state(&r, &key(&l, 3), "offered").await;
    r.engine.transfer_action(&key(&l, 3), "accept").unwrap();
    let Message::Accept { files, .. } = l.next_msg().await else { panic!() };
    assert_eq!(files[0].resume_from, 0);
}

/// After a Wi-Fi change the old connection can hang for a while with a transfer in it. When it ends at last, only what
/// belonged to it may fail, not what the phone has started since.
#[tokio::test]
async fn an_old_connection_that_ends_late_leaves_the_new_ones_transfers_alone() {
    let r = rig("x-late");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let mut old = link_for(&r, &phone).await;
    settle().await;
    // The PC sends more than fits on the way, and nobody reads it: the old connection is stuck.
    let (id, _) = pc_sends(&r, &mut old, &[("big.bin", data(2_000_000, 5))]).await;
    old.send_msg(Message::Accept { id, files: vec![vex_link::message::AcceptFile { idx: 0, resume_from: 0 }] }).await;
    wait_state(&r, &key(&old, id), "active").await;
    settle().await;

    let mut new = link_for(&r, &phone).await;
    new.send_msg(Message::Offer { id: 3, files: offer_of("doc.bin", &data(50_000, 6)) }).await;
    wait_state(&r, &key(&new, 3), "offered").await;
    wait_state(&r, &key(&old, id), "failed").await;
    drop(old);
    settle().await;
    settle().await;
    wait_state(&r, &key(&new, 3), "offered").await;
    r.engine.transfer_action(&key(&new, 3), "accept").unwrap();
    assert!(matches!(new.next_msg().await, Message::Accept { id: 3, .. }));
}

/// Removing the phone counts for a connection that is still waiting for the old one to end.
#[tokio::test]
async fn removing_the_phone_while_it_reconnects_still_ends_the_new_connection() {
    let r = rig("x-late-revoke");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let mut old = link_for(&r, &phone).await;
    settle().await;
    let (id, _) = pc_sends(&r, &mut old, &[("big.bin", data(2_000_000, 5))]).await;
    old.send_msg(Message::Accept { id, files: vec![vex_link::message::AcceptFile { idx: 0, resume_from: 0 }] }).await;
    wait_state(&r, &key(&old, id), "active").await;
    settle().await;
    let mut new = link_for(&r, &phone).await;
    settle().await;
    r.engine.revoke_device(&phone.device_id()).unwrap();
    assert!(matches!(new.next_msg().await, Message::Revoked));
}

#[tokio::test]
async fn a_corrupted_partial_is_detected_by_the_final_hash() {
    let r = rig("x-corrupt");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let bytes = data(150_000, 13);
    {
        let mut l = link_for(&r, &phone).await;
        l.send_msg(Message::Offer { id: 1, files: offer_of("a.bin", &bytes) }).await;
        wait_state(&r, &key(&l, 1), "offered").await;
        r.engine.transfer_action(&key(&l, 1), "accept").unwrap();
        l.next_msg().await;
        for i in 0..3usize {
            l.send_chunk(1, 0, (i * 32768) as u64, &bytes[i * 32768..(i + 1) * 32768]).await;
        }
        settle().await;
    }
    settle().await;
    settle().await;
    // Damage the partial file on disk, as a failing disk or another program might.
    let part = downloads(&r).join(listing(&downloads(&r)).into_iter().find(|n| n.ends_with(".vexpart")).unwrap());
    let mut raw = std::fs::read(&part).unwrap();
    raw[10] ^= 0xFF;
    std::fs::write(&part, &raw).unwrap();
    let mut l = link_for(&r, &phone).await;
    l.send_msg(Message::Offer { id: 3, files: offer_of("a.bin", &bytes) }).await;
    wait_state(&r, &key(&l, 3), "offered").await;
    r.engine.transfer_action(&key(&l, 3), "accept").unwrap();
    let Message::Accept { files, .. } = l.next_msg().await else { panic!() };
    stream_file(&mut l, 3, 0, &bytes, files[0].resume_from).await;
    loop {
        match l.next_msg().await {
            m @ Message::FileResult { .. } => {
                assert!(!ok(&m), "the damaged partial must not become a file");
                break;
            }
            Message::Ack { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    assert!(listing(&downloads(&r)).is_empty(), "{:?}", listing(&downloads(&r)));
}

#[tokio::test]
async fn transfers_survive_a_restart_as_history() {
    let r = rig("x-history");
    let mut l = linked(&r).await;
    assert!(ok(&phone_sends(&r, &mut l, 1, "keep.txt", &data(500, 1), true).await.unwrap()));
    settle().await;
    let again = rig_in(r.dir.clone(), r.secrets.clone(), r.clock.clone());
    let t = again.engine.status().transfers;
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].state.as_str(), t[0].files[0].name.as_str()), ("done", "keep.txt"));
    again.engine.clear_transfer_history();
    assert!(again.engine.status().transfers.is_empty());
    let third = rig_in(r.dir.clone(), r.secrets.clone(), r.clock.clone());
    assert!(third.engine.status().transfers.is_empty(), "clearing is saved");
}

// ============================================================ PC -> phone

async fn pc_sends(r: &Rig, l: &mut Link, files: &[(&str, Vec<u8>)]) -> (u32, Vec<std::path::PathBuf>) {
    let src = r.dir.join("outbox");
    std::fs::create_dir_all(&src).unwrap();
    let paths: Vec<_> = files
        .iter()
        .map(|(n, b)| {
            let p = src.join(n);
            std::fs::write(&p, b).unwrap();
            p
        })
        .collect();
    r.engine.send_files(&l.device_id, paths.clone()).unwrap();
    let Incoming::Control(Message::Offer { id, files: offered }) = l.next().await.unwrap() else { panic!("expected an offer") };
    assert_eq!(id % 2, 0, "the PC uses even ids");
    assert_eq!(offered.len(), files.len());
    (id, paths)
}

/// The phone's receiving side: accept, take chunks, ack, verify, report. Returns what it saved.
async fn phone_receives(l: &mut Link, id: u32, offered: usize) -> Vec<Vec<u8>> {
    l.send_msg(Message::Accept { id, files: (0..offered as u32).map(|i| vex_link::message::AcceptFile { idx: i, resume_from: 0 }).collect() }).await;
    let mut out = Vec::new();
    let mut sizes: Vec<Option<(FileReceiver, Vec<u8>)>> = (0..offered).map(|_| None).collect();
    let _ = &mut sizes;
    let mut cur: Option<(u32, FileReceiver, Vec<u8>)> = None;
    while out.len() < offered {
        match l.next().await.expect("the PC closed") {
            Incoming::Chunk(c) => {
                let (_, rcv, buf) = cur.get_or_insert_with(|| (c.idx, FileReceiver::new(u64::MAX / 2), Vec::new()));
                rcv.accept(c.offset, &c.data).unwrap();
                buf.extend_from_slice(&c.data);
                if let Some(a) = rcv.ack_due() {
                    l.send_msg(Message::Ack { id, idx: c.idx, offset: a }).await;
                }
            }
            Incoming::Control(Message::FileDone { idx, sha256, .. }) => {
                let (_, _, buf) = cur.take().unwrap_or((idx, FileReceiver::new(0), Vec::new()));
                let good = sha(&buf) == sha256;
                l.send_msg(Message::FileResult { id, idx, ok: good, reason: (!good).then(|| "hash".to_string()) }).await;
                assert!(good, "the PC sent a checksum that does not match what it sent");
                out.push(buf);
            }
            Incoming::Control(other) => panic!("unexpected {other:?}"),
        }
    }
    out
}

#[tokio::test]
async fn pc_to_phone_sends_files_in_order_with_correct_hashes() {
    let r = rig("x-send");
    let mut l = linked(&r).await;
    let files = vec![("one.bin", data(90_000, 21)), ("empty.txt", vec![]), ("two.bin", data(2_500_000, 22))];
    let (id, _) = pc_sends(&r, &mut l, &files).await;
    wait_state(&r, &key(&l, id), "waiting").await;
    let got = phone_receives(&mut l, id, files.len()).await;
    for (i, (_, b)) in files.iter().enumerate() {
        assert_eq!(&got[i], b, "file {i}");
    }
    wait_state(&r, &key(&l, id), "done").await;
    let t = r.engine.status().transfers.into_iter().find(|t| t.key == key(&l, id)).unwrap();
    assert_eq!((t.direction.as_str(), t.done_bytes, t.total_bytes), ("send", 2_590_000, 2_590_000));
}

#[tokio::test]
async fn pc_to_phone_declined_by_the_phone() {
    let r = rig("x-send-decline");
    let mut l = linked(&r).await;
    let (id, _) = pc_sends(&r, &mut l, &[("a.bin", data(1_000, 1))]).await;
    l.send_msg(Message::Decline { id, reason: "No thanks".into() }).await;
    wait_state(&r, &key(&l, id), "declined").await;
    let t = r.engine.status().transfers.into_iter().find(|t| t.key == key(&l, id)).unwrap();
    assert!(!t.can_retry, "a declined send is not retried automatically");
}

#[tokio::test]
async fn pc_to_phone_cancelled_by_the_pc_while_sending() {
    let r = rig("x-send-cancel");
    let mut l = linked(&r).await;
    let (id, _) = pc_sends(&r, &mut l, &[("big.bin", data(8_000_000, 1))]).await;
    l.send_msg(Message::Accept { id, files: vec![vex_link::message::AcceptFile { idx: 0, resume_from: 0 }] }).await;
    // Read a few chunks without acknowledging: the PC must stop at the window, not stream 8 MB into memory.
    let mut got = 0u64;
    for _ in 0..32 {
        if let Some(Incoming::Chunk(c)) = l.next().await {
            got += c.data.len() as u64;
        }
    }
    assert!(got <= vex_link::transfer::sender::WINDOW + 64 * 1024, "sent {got} bytes without an acknowledgement");
    r.engine.transfer_action(&key(&l, id), "cancel").unwrap();
    loop {
        match l.next().await {
            Some(Incoming::Control(Message::Cancel { .. })) | None => break,
            _ => {}
        }
    }
    wait_state(&r, &key(&l, id), "cancelled").await;
}

#[tokio::test]
async fn pc_to_phone_cancelled_by_the_phone() {
    let r = rig("x-send-cancel2");
    let mut l = linked(&r).await;
    let (id, _) = pc_sends(&r, &mut l, &[("big.bin", data(4_000_000, 1))]).await;
    l.send_msg(Message::Accept { id, files: vec![vex_link::message::AcceptFile { idx: 0, resume_from: 0 }] }).await;
    l.next().await;
    l.send_msg(Message::Cancel { id, reason: "Cancelled".into() }).await;
    wait_state(&r, &key(&l, id), "cancelled").await;
}

#[tokio::test]
async fn pc_to_phone_can_be_retried_after_a_lost_connection() {
    let r = rig("x-send-retry");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let (id, _) = {
        let mut l = link_for(&r, &phone).await;
        let (id, p) = pc_sends(&r, &mut l, &[("a.bin", data(3_000_000, 3))]).await;
        l.send_msg(Message::Accept { id, files: vec![vex_link::message::AcceptFile { idx: 0, resume_from: 0 }] }).await;
        l.next().await;
        (id, p)
    }; // Wi-Fi lost mid-transfer
    settle().await;
    settle().await;
    let key0 = format!("{}:{id}", phone.device_id());
    wait_state(&r, &key0, "failed").await;
    assert!(r.engine.status().transfers.iter().find(|t| t.key == key0).unwrap().can_retry);
    let mut l = link_for(&r, &phone).await;
    r.engine.retry_transfer(&key0).unwrap();
    let Incoming::Control(Message::Offer { id: id2, .. }) = l.next().await.unwrap() else { panic!() };
    assert_ne!(id2, id, "a retry is a new transfer");
    let got = phone_receives(&mut l, id2, 1).await;
    assert_eq!(got[0], data(3_000_000, 3));
}

#[tokio::test]
async fn sending_to_a_phone_that_is_not_connected_or_too_old_is_refused_clearly() {
    let r = rig("x-refuse");
    let phone = pair(&r.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let f = r.dir.join("a.txt");
    std::fs::write(&f, b"hi").unwrap();
    let e = r.engine.send_files(&phone.device_id(), vec![f.clone()]).unwrap_err();
    assert!(e.contains("not connected"), "{e}");
    let _old = link_v1(&r, &phone).await;
    let e = r.engine.send_files(&phone.device_id(), vec![f.clone()]).unwrap_err();
    assert!(e.contains("too old"), "{e}");
    // and a folder, a missing file, or nothing at all
    let r2 = rig("x-refuse2");
    let phone2 = pair(&r2.engine, &tokio::runtime::Handle::current(), "Nord").await;
    let _l = link_for(&r2, &phone2).await;
    assert!(r2.engine.send_files(&phone2.device_id(), vec![]).is_err());
    assert!(r2.engine.send_files(&phone2.device_id(), vec![r2.dir.clone()]).unwrap_err().contains("not a file"));
    assert!(r2.engine.send_files(&phone2.device_id(), vec![r2.dir.join("missing.bin")]).is_err());
}

#[tokio::test]
async fn only_a_trusted_connected_phone_can_receive_a_transfer_action() {
    let r = rig("x-keys");
    assert!(r.engine.transfer_action("nonsense", "accept").is_err());
    assert!(r.engine.transfer_action(&format!("{}:2", "a".repeat(32)), "accept").is_err());
    assert!(r.engine.transfer_action(&format!("{}:2", "a".repeat(32)), "explode").is_err());
    assert!(r.engine.retry_transfer("zzz").is_err());
}

// ---- helpers that need the plain session plumbing

async fn link_for(r: &Rig, phone: &Identity) -> Link {
    let (mut p, mut t) = session(&r.engine, phone).await.expect("a trusted phone is answered");
    let hello = t.open_message(&p.recv().await.unwrap()).unwrap();
    assert!(matches!(hello, Message::Hello { .. }));
    Link { p, t, device_id: phone.device_id() }
}

/// A phone whose app is still on session version 1 (before file transfer existed).
async fn link_v1(r: &Rig, phone: &Identity) -> Link {
    let (init, m1) = SessionInitiator::start(phone, &r.engine.public_key()).unwrap();
    let mut p = connect(&r.engine);
    p.send(&frame::with_mode(MODE_SESSION, &m1)).await;
    let m2 = p.recv().await.expect("the PC answers a trusted phone");
    let (t, hello) = init.finish_with_version(&m2, "Old phone", 1).unwrap();
    p.send(&hello).await;
    let mut l = Link { p, t, device_id: phone.device_id() };
    assert!(matches!(l.next_msg().await, Message::Hello { .. }));
    settle().await;
    l
}

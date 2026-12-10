# VEX Connect, Stage 3: local file transfer

Status: implementation plan (written before coding). The "Results" sections at the end are filled in when the stage is finished.

## 1. What the audit found

* **Wire.** One TLS 1.3 connection per phone, then a Noise `IK` session (`vex-link`). Plaintext messages are JSON, at most
  16 KiB, inside frames of at most 64 KiB (`u16` length). There is no binary message type and no flow control.
* **Rekeying was deferred in Stage 2.** The Noise library offers `rekey_outgoing` / `rekey_incoming` but leaves the timing to
  the application. A time-based rule cannot be applied identically on both sides without extra messages, so it uses a
  **message count** instead (section 3).
* **PC engine** (`src-tauri/src/connect/engine.rs`): one `select!` loop per connection reads frames, answers pings and
  writes. That is fine for control messages. It would deadlock under bulk transfer in both directions at once, because a loop
  that is blocked writing is not reading. Transfers therefore get a separate reader task and writer task.
* **Android** (`core/link`): the read loop and a ping coroutine both call `io.write(client.seal(...))`. The seal and the write
  are two steps, so two threads can seal message *n* and *n+1* and write them in the other order, which the receiver
  rejects (nonces must arrive in order). Harmless with one ping every 15 s, a real bug with thousands of chunks. Fixed in
  this stage by sealing and writing under one lock, with a dedicated writer.
* **Existing assets reused:** the pairing/trust model, the pinned TLS, `vex-core::connect::DeviceBook`, `jsonfile` atomic
  saves, the Tauri dialog plugin (already used by screenshots), the Android `transfers` Room table, the Transfers screen.

## 2. Design

All transfer traffic uses the **existing encrypted session**. No new port, socket or protocol family.

```
sender                                         receiver
  Offer{id, files[{idx,name,size,modified?}]} ->            validates, asks the user
  <- Accept{id, files[{idx, resume_from}]}  (or Decline{id, reason})
  Chunk{id, idx, offset, bytes}  x N  ->                    writes <name>.<key>.vexpart, hashes while writing
  <- Ack{id, idx, offset}      (every 256 KiB written, and at the end of a file)
  FileDone{id, idx, sha256} ->                              compares with its own running hash
  <- FileResult{id, idx, ok, reason?}                       renames .vexpart to the final name only when ok
  Cancel{id, reason} (either side, any time)
```

* **Chunks are binary**, not JSON: plaintext `0x01 | id u32 | idx u32 | offset u64 | bytes` (32 KiB payload).
* **Flow control:** the sender may have at most 1 MiB unacknowledged per file. Memory use is one chunk plus the window, on
  both sides, whatever the file size. TCP back-pressure does the rest.
* **Transfer ids** are chosen by the sender; the phone uses odd ids and the PC even ones, so a bare id says who is sending.
* **Resume.** The receiver names the partial file after a hash of *(device, file name, size, modified time)*, so a retry finds
  it. `Accept.resume_from` is the partial's length. The sender hashes the skipped prefix without sending it, so the final
  SHA-256 still covers the whole file. A changed source file or a corrupted partial fails the hash check and the partial is
  deleted. A **user cancel** also deletes the partial; a **disconnect** keeps it.
* **Never overwrites.** A name that already exists in the destination becomes `name (1).ext`, `name (2).ext`, and so on.
* **Hostile names.** Only the final path segment, no `\ / : * ? " < > |`, no control or bidi/zero-width characters, no trailing
  dots or spaces, Windows reserved device names prefixed, length capped, and never empty. Both sides sanitise independently,
  so a malicious peer cannot choose a path.
* **Limits:** 100 files per offer, 20 GiB per file, 3 transfers at once per phone, an offer unanswered for 2 minutes is
  declined. Free disk space is checked before accepting.
* **Version.** The session `Hello` now carries version 2. Transfers need both sides at 2. A version-1 peer still connects and
  pairs; offering it a transfer says the phone or PC app needs updating. The QR/pairing version is unchanged.

## 3. Noise rekeying decision

Each direction of a session rekeys (`REKEY`, Noise spec section 4.2) after every **8,192 messages**: the sender after sealing
message 8192, 16384, ... and the receiver after opening the same numbered message. Messages are ordered and none can be
skipped (the nonce check fails otherwise), so both sides agree without any extra message. At 32 KiB per chunk that is a new
key about every 256 MiB, which limits what a future key compromise could decrypt. Time-based rekeying was dropped because it
cannot be synchronised without signalling; sessions are short and every session starts with fresh ephemeral keys. Pairing
(`IKpsk2`) is unchanged.

## 4. Scope kept out

No relay or internet transfer, no clipboard or notification sync, no remote control, and **no background service**. The phone
keeps its link up while a transfer is running even if the app is moved to the background, but Android may suspend the app;
that is stated as a limitation, and a foreground service is left as a decision for you.

## 5. Order of work

1. Shared Rust (`vex-link`): names, offer validation, messages, chunk codec, rekey, sender/receiver state. Unit tests.
2. PC engine: reader/writer split, transfer manager, approval, history, commands. Loopback tests with a Rust "phone".
3. PC page: send files, approve, progress, history, download folder.
4. Android native bridge (UniFFI) and Kotlin transfer manager, Transfers screen, folder choice, share-sheet entry.
5. CI for both, fix what CI finds, documentation.

## 6. Resumable partial files: identical files in one offer
A partial (`.vexpart`) file is named from the device, file name, size and modified time, so an interrupted download finds
its partial again. Two files in one offer with all four the same (for example two copies of one photo) would therefore have
written into the same partial file. Each file now also carries its position among identical files ("occurrence"), mixed into
the key only when above 0, so the names of ordinary partials are unchanged. This is applied on the PC and on the phone, which
call the same function. A file the sender calls finished but that is short, too long or fails its checksum is deleted, never
left to be "resumed". Tests: `names::partial_files_are_named_by_...`, the PC integration tests in
`src-tauri/src/connect/engine_transfer_tests.rs`, and the Android transfer manager tests.

## 7. Bug: choosing a file on the phone did nothing (found on a real phone)

**Report (OnePlus Nord CE 3 Lite, OxygenOS 15):** after choosing a JPG in Android's file picker the app returned to Transfers
and nothing happened: no progress, no error, no transfer entry, no approval request on the PC.

**What the code does (this is read from the code; there was no logcat to capture, and CI cannot run the app):**
1. `MainActivity.onStop` told `LinkManager` the app had left the screen, which closed every PC link at once. Android's file
   picker is another app's screen, so opening it stopped the activity.
2. Android delivers the picker result right after `onStart`, before the links have reconnected (reconnecting needs discovery,
   a TLS connection and a handshake).
3. The picker callback read the chosen PC from the screen state *at that moment* (`sendToNow?.let { onSend(...) }`). No PC was
   connected, so the value was null and the callback quietly did nothing. This is the only path in the send flow that
   produced no message: `stat` failures, an empty selection, `TransferManager.send` refusals and failures after the offer
   all already ended in a message or a history row.

This matches every symptom, including that nothing reached the PC. It could not be confirmed on the device from here. If the
fix does not cure it, the new messages (below) will say where it stopped.

**Fix:**
* `VisibilityGrace`: the links stay open for 20 s after the app leaves the screen and are only closed if it has not come back.
  Coming back inside the grace period changes nothing; after it, discovery and the links restart as before.
* The PC is fixed when "Choose files" is tapped (saved, so it also survives the activity being recreated) and passed to the
  send, instead of being looked up when the picker returns.
* If the link is still reconnecting when the files arrive, the screen says "Reconnecting to the PC…" and waits up to 10 s.
* Every failure now shows a message on the Transfers screen: no PC chosen, PC unreachable, files unreadable, and an
  unexpected error (with its type and text, also written to the system log). The failure to read a picked file is logged too.

**Tests:** `VisibilityGraceTest` (the picker round trip closes nothing; leaving longer than the grace closes the links;
quick app switches close nothing), `SendFlowTest` (an already connected PC is used at once; a link that returns while the
result is handled is waited for; an unreachable PC is reported after the timeout), and a screen test that every send failure
message is displayed with a Dismiss button.

**Known limit:** if the phone stays away longer than 20 s (a slow picker, a camera app) the links are closed and the send waits
for them to reconnect, up to 10 s.

## 8. Cancel versus failure (Stage 4 alignment)
`Cancel` is used for two things: the user cancelling on purpose (reason `Cancelled`, or none) and a side stopping because of a
problem (a descriptive reason such as "Not enough space"). Both sides now record the first as **cancelled** and the second as
**failed** with that reason, so the PC's island and the phone's Transfers screen always agree. See `docs/VEX_CONNECT_STAGE4.md`.

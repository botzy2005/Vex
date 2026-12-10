# VEX Connect, Stage 4: transfers on the Dynamic Island

Plan written before any Stage 4 code (2026-12-10). It is updated at the end with what was actually built and tested.

## 1. What the audit found

* **One transfer record already exists and stays the only one.** `src-tauri/src/connect/hub.rs` (`Hub`) holds every transfer:
  offered, waiting, active and the saved history (100 finished, `connect-transfers.json`). `Hub::view()` turns it into
  `TransferView`, which the Connect window shows. Stage 4 adds **no second history and no second store**: the island reads
  the same records.
* **Progress already reaches every window.** The hub notifies at most every 250 ms while bytes move (`notify_throttled`),
  and the engine emits one app-wide `connect-changed` event. The island window is a normal window of the same app, so it
  receives it. Nothing needs to be polled.
* **What the island lacks:** it never asks for transfers. `connect_status` would work but also builds the QR code, the
  device list and all 100 history rows on every event, four times a second. A small command, `connect_island_transfers`,
  returns only what the island needs: everything unfinished plus the three most recently finished.
* **Island structure** (`src/island/`): `resolveCompactView` picks one compact view by priority; `computeLayout` sizes the
  pill per view; tabs open the expanded panels; `useAutoHide` decides when it hides. Reveal rules from Stage 2 of the
  desktop controls: only the edge strip, the shortcut, the tray and the screenshot confirmation reveal a hidden island.
* **Incoming offers need a place to be answered.** Today an offer from a phone is only visible if the Connect window is
  open. The island is the natural place, so offers appear there with Accept and Decline.
* **Android:** the Transfers screen reads the phone's own copy of each transfer. Both sides learn about a transfer's end from
  protocol messages, so state matches, except for one label (section 5).

## 2. Design

### 2.1 Data
`Hub::island_view(recent)` -> `Engine::island_transfers()` -> command `connect_island_transfers` -> `Backend.connectIslandTransfers()`.
The island hook refetches on `connect-changed` with at most one request in flight (events that arrive meanwhile cause exactly
one more fetch), so a fast transfer cannot queue up work. When VEX Connect is off or the island option is off, the hook does
nothing: no subscription, no timers.

### 2.2 Pure logic (`src/island/transfers.ts`, unit-tested)
`buildModel(list, now, resultMs, selectedKey, dismissed)` returns what the island shows:
* **open** transfers (offered, waiting, active) and **settled** ones (finished less than `resultMs` ago, not dismissed);
* the **current** transfer: the one the user selected, otherwise an offer that needs an answer, otherwise the first active one,
  otherwise one that is waiting for the phone, otherwise the newest settled one;
* counts, and the time the next result expires (the hook sets one timer for it, nothing runs while idle).
Formatting reuses `src/connect/transferFormat.ts` (sizes, speed, ETA, percent, wording): the island and the Connect window can
never disagree.

### 2.3 Compact island
New compact view `transfer`, priority below the assistant, screenshot and notification previews and above lyrics and media.
It shows a direction arrow, the file name (or "3 files"), the percentage, a count when more than one transfer is open, and a
thin progress line that animates with `transform: scaleX` only (no layout work, nothing runs when idle). Results show a check,
a cross or a stop mark for `resultMs` (default 5 s, configurable 2 to 30 s) and then the island returns to what it showed before:
that is the automatic collapse. A click opens the Transfers tab.

### 2.4 Expanded island
New tab **Transfers**, shown only while VEX Connect is on and the island option is on (so nothing changes for anyone else).
For the selected transfer: file name and type, direction, device, transferred of total, speed, time left, progress bar and
Cancel (or Accept/Decline for an offer, Show in folder for a received file, Retry for a failed send). With more than one open
transfer a row of chips switches between them. Recent results are listed below. "Open VEX Connect" opens the full page.

### 2.5 Hiding and focus
Transfers never reveal a hidden island by default. A new setting, **Show the island when a transfer starts or finishes**
(`connect.revealOnTransfer`, default off), turns that on. The reveal uses the same `hide.reveal()` call as the screenshot
toast and does not take keyboard focus.

### 2.6 Settings (all in the existing `connect` section, defaults parity-tested)
`islandTransfers` (default on), `revealOnTransfer` (default off), `resultDelaySecs` (default 5, clamped 2 to 30).

## 3. Reliability rules
* A transfer's state comes only from the hub. The island never infers "finished" from progress, so a transfer cannot stay
  "active" after the hub moved it on; the next event (or the one after a disconnect, where the hub fails the transfer) updates it.
* If the hub is unreachable the island keeps the last known list for one more fetch and shows nothing new; an error in the
  fetch is never shown as a transfer.
* Timers: one for the next result expiry, cleaned up when the model changes or the hook unmounts.

## 4. Tests planned
Vitest for the model (started, progress, completed, failed, cancelled, declined, several at once, selection, expiry, dismissal,
disconnect and reconnect). Playwright on the island page with the existing Connect test harness: compact view per state,
expanded panel and actions, switching, auto-collapse, no reveal when hidden, reveal when enabled, all six presets, and the
existing island behaviour. Rust for the snapshot and the settings. Kotlin for the label alignment.

## 5. Android consistency
Audit target: the same transfer must end with the same word on both screens. Known gap to check: a transfer cancelled on the
PC while the phone is sending was recorded on the phone as "failed" (reason "Cancelled on the PC"), while the PC shows
"cancelled". No new service, no background work.

## 6. Out of scope
Remote transfers, clipboard, notifications, remote control, a background service, any new history store.

---

# What was built (written after the work)

## Files
* Rust: `crates/vex-core/src/settings.rs` (three `connect` settings), `src-tauri/src/connect/hub.rs` (`island_view`, completed
  transfers now fill their byte counts), `engine.rs` (`island_transfers`), `mod.rs` + `lib.rs` (command
  `connect_island_transfers`), `xfer.rs` (cancel rule, below).
* Frontend: `src/island/transfers.ts` (pure model), `useIslandTransfers.ts`, `TransferViews.tsx` (pill and Transfers tab),
  `layout.ts`, `App.tsx`, `icons.tsx`, `src/styles/island.css`, `src/settings/ConnectPage.tsx`, `controls.tsx` (Toggle can be
  disabled), backend interface, Tauri and test backends, `src/shared/{types.ts,defaults.json}`.
* Android: `TransferManager.kt` (cancel rule) and its tests. Nothing else changed on the phone; no service was added.

## Behaviour
* **Pill:** a transfer shows from the moment it is offered or started: arrow (up for PC to phone, down for phone to PC), the
  file name or "3 files", a count when several are open, the percentage and a thin progress line. An incoming offer shows
  "Nord wants to send holiday.jpg". Results stay for 2 to 30 s (default 5) and then the pill returns to what it showed.
* **Transfers tab (expanded):** file name and type ("JPG image"), direction and phone, state, transferred of total, speed,
  time left, progress bar; Accept and Decline for an offer; Cancel for a running transfer; Show in folder for a received
  file; Retry for a failed send; chips to switch between open transfers; the last results; an Open VEX Connect link.
  Errors from an action are shown, not swallowed. The tab exists only while VEX Connect and the island option are on.
* **Hidden island:** unchanged by default. With Settings > Phone > "Show the island when a transfer starts or ends" on, a new
  or changed transfer reveals it and keeps it up while a transfer is open.
* **Seen results:** a result you looked at in the Transfers tab does not reappear on the pill.
* **History:** there is still only the Stage 3 history. The island reads it (`Hub::island_view`: everything unfinished plus the
  three most recently finished, the same records as `Hub::view`).

## Cancel and failure labels now match on both screens (protocol convention, no new message)
A `Cancel` message with the reason `Cancelled` (or none) is a deliberate cancel and is shown as **Cancelled**. A `Cancel` with
any other reason is the peer reporting a problem and is shown as **Failed** with that reason. Both sides already sent
`Cancelled` for a deliberate cancel. Before: the phone showed "Failed" when the PC cancelled an upload, the PC showed
"Cancelled" when the phone failed, and the reverse for downloads. Existing tests that simulated a deliberate cancel with
other texts ("changed my mind", "stop", "stopped") were changed to send `Cancelled`, which is what a real peer sends; tests
for the problem-report case were added on both sides.

## Fixed on the way
* A transfer marked done now also has all its files' byte counts filled (it could read 50% while done).

## Tests
* Rust: hub snapshot (same records as the history; progress, completion, cancel, failure; several at once; disconnect then
  reconnect), settings defaults and bounds (TS and Rust defaults still equal), cancel rule (cancel, problem reason, blank).
* Vitest: the island model (started, progress, completed, failed, cancelled, declined, several, selection, expiry, dismissal,
  disconnect and reconnect, file types, refresh coalescing) and the compact-view priority.
* Playwright (`tests/island_transfers_ui_test.py`, island page with the Connect stand-in): see the list in the file; includes
  all six appearance presets, a hidden island staying hidden, no timers while idle, and a layout check on the pill.
* Kotlin: cancel and problem-report cases for both directions. They run in Android CI; they cannot run in the sandbox.

## Known limits
* The island does not open by itself when a transfer starts; the pill changes and a click or hover opens the tab.
* With Auto-Hide on and the reveal option off, an incoming offer is not visible until you bring the island back; it is
  declined automatically after 2 minutes if nobody answers (unchanged from Stage 3).
* The pill follows one transfer at a time (an offer first, then the first running one). The count shows how many are open;
  switching is in the Transfers tab.
* Speed and time left are the PC's measurements; the phone shows its own on its screen, so the two may differ slightly.
* The Windows-only behaviour (transparent window sizing, Auto-Hide on real hardware) has not been run on a PC.

## Real-device checklist (ASUS laptop + OnePlus)
- [ ] Settings > Phone: the three island options are there; defaults are on, off, 5 s.
- [ ] Phone sends a photo: the pill shows the offer; click it; Accept; watch percent, speed, time left; it ends with a green check and returns to normal after 5 s.
- [ ] Send a large video from the phone: the island stays responsive (hover, click, move it) during the transfer.
- [ ] PC sends a file to the phone: up arrow, "Waiting for <phone>", then progress.
- [ ] Two files at once: the count appears; the chips switch; each shows its own progress.
- [ ] Cancel from the island: the phone shows Cancelled too. Cancel from the phone: the island shows Cancelled.
- [ ] Turn Wi-Fi off on the phone mid-transfer: the island shows Failed; turn it on, send again, it works.
- [ ] Auto-Hide on: a transfer does NOT bring the island back. Turn the reveal option on: it does, and stays while a transfer is open.
- [ ] Switch through the six presets while a transfer runs: pill and tab look right.
- [ ] Music playing: the transfer replaces the song on the pill, then the song comes back.
- [ ] Show in folder opens the right folder for a received file.

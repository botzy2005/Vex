# VEX redesign: progress and plan

This file is the single place to resume the redesign from (it survives session and usage-limit interruptions).
Each stage: one commit, tests, Windows CI green, a short report with before/after screenshots.

## Working agreement (from the user, 2026-12-11)

* Stages run one at a time with separate commits, tests and CI.
* After Stage 2's approval (given 13:40), later stages proceed **without waiting for routine approval**.
* Stop only for: critical blockers, unresolved test failures, security concerns, paid services, or decisions that need
  the user's physical-device testing. Never claim hardware testing passed unless the user reports it.
* No paid API usage. A standing `send_later` reminder resumes the session after usage-limit resets; re-arm it.
* Do not touch: installer/CI workflow, Rust/frontend boundaries, existing settings (no removals), File Tray (stays out),
  MSIX (not added), voice assistant / wake word (not added).

## Decisions

* Native Mica for rectangular windows on Windows 11, clean fallback elsewhere (planned with Stage 5).
* Dynamic Island stays painted black glass.
* Expanded island 540 x 300 x size setting, for every tab.
* Quit lives in the island's More menu.
* Quick Launcher: complete redesign in Stage 9 (after island and main app); not modified before then.
* Lyrics: no invented sweep for line-level lyrics; word sweep only with genuine word timestamps (Stage 3c: LRCLIB's
  Lyricsfile, no paid or private sources); the lyrics
  animation-speed setting is cosmetic only. Position-correction threshold and buffering detection are decided from
  real timing logs recorded on the user's laptop (Stage 3b), not assumptions.

## Stages

| Stage | Scope | Status |
|---|---|---|
| 1 | Design foundations (tokens, type scale, primitives) | Done, `d4d8b29`, device-tested and approved |
| 2 | Dynamic Island shell | Done, `af32af9`, device-tested and approved |
| 3a | Lyrics: timing log, line vs word highlighting, one text run, fit inside the island, duration-aware matching | Done (see git log), needs device test |
| 3b | Lyrics synchronisation from the user's timing logs (Spotify, Brave) | Implemented and regression-tested from real logs (see docs/REDESIGN_STAGE3B.md); **not yet physically verified**: needs a re-recording with the new build, plus buffering, Windows Media Player, a long session and a speed change |
| 3c | Lyrics: character-by-character karaoke sweep from LRCLIB's real word timing (Lyricsfile); line-level fallback; Stage 3b untouched | Implemented and tested automatically (see docs/REDESIGN_STAGE3C.md); **not yet physically verified** |
| 4 | Expanded panels (media, notifications, clipboard, widgets, transfers, assistant header) | Done (see git log), needs device test |
| 5 | Main app: window, sidebar, settings, Appearance Studio, Mica | Done (see git log), needs device test (Mica on Windows 11) |
| 6 | Widgets Hub: Mica, one accent, suggestions, card titles, Pomodoro CSS leak fix | Done (see git log), needs device test (Mica on Windows 11) |
| 7 | AI Assistant: provider picker, growing composer, copy, one error at a time, no voice button | Done (see git log), needs device test |
| 8 | VEX Connect: Windows window (Mica, switch, one accent per phone); Android Daylight colours + contrast test | Done (see git log), needs device tests (Mica; phone) |
| 9 | Utilities: Quick Launcher full redesign, screenshot editor (one accent, one stylesheet layer), clipboard rows | Done (see git log), needs device test |
| 10 | Final QA: accessibility audit and fixes (46 surfaces), clean-up, hardware test plan | Done (see git log) |

## Stage 3b inputs still wanted from the user

The first two logs (Spotify, Brave) are analysed in docs/REDESIGN_STAGE3B.md. Still wanted:

Settings > Developer > Playback timing log: turn on, play songs with synced lyrics in each player you use (Spotify,
a browser, Windows Media Player, ...), press **Line started** when a line is heard, include a pause, a seek and a
buffering moment if possible, turn off, and share the CSV files (Show file).

## Hardware checks still pending (none has been performed; CI does not count)

The full checklist is in `docs/HARDWARE_TEST_PLAN.md`.


* Stage 3b: re-record with the new build (Brave resume, Spotify paused restart) and the scenarios not yet captured: mid-song buffering, Windows Media Player, a 30 to 45 minute session, a speed change.
* Stage 3c: a song whose lyrics footer says "word timing" sweeps letter by letter with the singer (collapsed and
  expanded), smoothly on WebView2; pause, seek, track change; a "line timing" song lights whole lines.
* Stage 4: expanded panels on the laptop.
* Stage 5: Settings window with Mica on Windows 11 (and the solid fallback).
* Stage 6: Widgets Hub with Mica on Windows 11.
* Stage 7: assistant chat on the laptop with a real provider (picker, composer, copy).
* Stage 9: Quick Launcher, screenshot editor and clipboard on the laptop.
* Stage 8: VEX Connect window with Mica on Windows 11, and the Android app's colours on the OnePlus Nord CE 3 Lite.

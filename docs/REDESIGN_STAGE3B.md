# VEX redesign, stage 3b: lyrics synchronisation from real timing logs

Everything below comes from two logs recorded with Settings > Developer > Playback timing log on the user's Windows
laptop (ASUS TUF F15) on 11 December 2026, analysed with `tools/timing_report.py`. Nothing was simulated.

| File | Player | Length | Playing | Lines shown | "Line started" marks |
|---|---|---|---|---|---|
| media-timing-1797012199675.csv | Spotify (Store app) | 13.3 min, 4 songs | 274 s | 53 | 31 |
| media-timing-1797013037388.csv | Brave (Chromium) | 1.9 min, 1 song | 75 s | 32 | 25 |

The Spotify log includes pauses, seeks while paused, a restart to 0, a natural track change and a skip (Next). The
Brave log includes a resume from pause. Neither log contains mid-song network buffering, a playback-speed change or a
long uninterrupted session (see "Not measured yet").

## What the players do

**Spotify** publishes a new position about every 4.5 s while playing (median 4507 ms) and keeps re-publishing the
same position every 4.5 s while paused. Every report agrees with the wall clock: between consecutive reports the
position moved exactly as much as time passed (median 0 ms, p5/p95 ±1 ms). Drift over the two stretches of more than a
minute was -488 and +96 ppm (at most about 0.1 s over a whole song). Near the end of a track it reports more often
(down to 21 ms apart), still consistent. On a track change the new position (24 ms) arrives one reading before the
new title.

**Brave** publishes on state changes only. After Play it reported **"Playing" for 1.6 s while the position stayed at
1.12 to 1.14 s**, re-publishing every ~270 ms (the audio had not started yet). Then it published one reading
(1.222 s) and nothing more for the next 73 s; extrapolating from that one reading stayed correct to the end (the
marks below agree).

## How VEX followed them (before the fix)

* **Steady playing**: the position the lyrics use matched the player's report to within 50 ms the whole time on both
  players (median 0 ms; |error| > 250 ms for 0 % of Spotify playing time).
* **Lines vs what was heard**: the marks landed a median of 400 ms (Spotify, p5 131 / p95 791) and 482 ms (Brave,
  p5 387 / p95 900) after the start of the line the island showed. That is the listener's reaction time plus any offset
  in the lyrics files: the island changed lines a median of 15 ms after each line's time on its own clock (within 25 ms except where it landed inside a line after a seek, a resume or a track start), and the
  two players' medians differ by 82 ms, well inside the spread of the marks. So no player is measurably early or late,
  and no per-player offset is justified by this data.
* **Bug 1, Brave start-up stall**: the UI extrapolated from the first reading while Brave's position stood still. It
  ran 1.6 s ahead, showed the second line at 36.34 s while the song was still at 1.13 s, then the 1.5 s correction
  fired and the lyrics **jumped back to the first line** 110 ms later (visible flicker). Root cause: the correction
  threshold (1500 ms) was larger than the stall, and each fresh reading that showed the stall was ignored.
* **Bug 2, restart while paused**: Spotify moved from 1.070 s to 0 while paused; the difference (1.07 s) was under the
  1.5 s threshold, so the island kept showing 1.070 s for 2 s until Play.
* Pauses, resumes, a +20 s seek while paused, a 94 s jump back to the start, the skip (Next) and the natural track
  change all reached the UI on the next reading.

## The fix

* The correction threshold (`SEEK_TOLERANCE_MS` in crates/vex-core/src/media.rs) is now **250 ms** instead of 1500 ms.
  Evidence: steady disagreement never exceeded 50 ms and paused positions never moved, so 250 ms leaves a 5x margin and
  never fired spuriously in either log; it corrects Brave's stall at the first fresh reading (~270 ms) and catches the
  paused restart. It also bounds long-session drift: at the worst drift measured (-488 ppm) a correction would come
  after about 8.5 minutes and move the lyrics by 0.25 s, instead of 1.5 s after 51 minutes.
* **Buffering detection**: the only stall in the data is the Brave start-up stall, and the player kept publishing
  readings through it, so re-syncing to each reading (above) is what the evidence supports. A separate "hold while
  buffering" mode was not added: Brave published no readings after its last start-up reading, so a hold based on that
  reading would have frozen the lyrics for the rest of the song. Mid-song buffering was not captured, so nothing more
  is decided about it.
* Unchanged, by design: line timing, word highlighting (only with genuine word timestamps; none of the 85 lines shown
  had them), pause/resume, seeking, track changes, playback-rate handling, the lyrics offset and the cosmetic
  animation speed.

## Regression tests

* `a_chromium_start_up_stall_does_not_run_the_lyrics_ahead` replays the first 45 readings of the Brave log through
  change detection at the log's 100 ms sampling and at the normal 500 ms poll: the UI stays within 700 ms of the
  reported position, the shown line never goes backwards, and the second line appears no more than 300 ms early.
  With the old 1500 ms threshold this test fails.
* `a_restart_while_paused_reaches_the_ui`: the Spotify 1.070 s to 0 restart while paused is sent; unchanged paused
  readings are not. Fails with the old threshold.
* `identical_and_naturally_advancing_state_is_not_re_emitted` now also asserts that a 400 ms disagreement is corrected
  (it used to assert the opposite) and that 200 ms is not.
* `tests/timing_report_test.py` covers the analyser (synthetic fixtures, arithmetic only).

## Not measured yet (needs the laptop)

* Mid-song network buffering (scenario 5), Windows Media Player, a 30 to 45 minute session, and a playback-speed change.
* A re-recording with this build, to confirm on the laptop that Brave no longer flickers on resume and that Spotify's
  paused restart now shows the right line. Until that is done, stage 3b is implemented and regression-tested but not
  physically verified.

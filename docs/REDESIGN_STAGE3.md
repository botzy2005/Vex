# VEX redesign, stage 3a: lyrics

Stage 3 is split as agreed: 3a ships everything that does not depend on measurements, plus a developer timing log;
3b sets the position-correction threshold and buffering detection from logs recorded on the user's laptop. Until then
the media engine's correction rule is unchanged (a re-sync when the UI is more than 1.5 s off, polled every 500 ms).

## Root causes addressed

| Finding (proposal section 3) | Stage 3a |
|---|---|
| Line-level LRC got an invented sweep speed (about 70 ms per letter) | Removed. A line without trustworthy word timing lights up as a whole at its timestamp. |
| New lines became readable 0.5 to 1 s after their timestamp (slides, letter stagger, 520 ms letter animation) | The new line is in place on the frame of its timestamp and fully opaque within 120 ms. Tested: within 60 ms of the timestamp, opaque 130 ms later. |
| The lyrics speed setting scaled those delays | Cosmetic only: it changes the fade (clamped 60 to 240 ms) and the list scroll, never when a line appears. Tested at 0.25x and 3x. |
| Per-letter scaling overlapped letters and wrote 2 styles per letter per frame | One text run per line; the sweep is a gradient mask driven by one CSS variable. |
| Lookups without a track length could pick another recording | An online lookup waits up to 1.5 s for the length; if a lookup ran without it, it runs again once the length arrives and drops the unverified result if nothing better is found. Records whose last line runs more than 3 s past the end of the track are rejected (in Rust, with tests). |
| Position correction threshold and buffering | Not changed yet (3b), by design: measured first. |

## Highlighting

* **Word timing is used only when it is reliable**: the words spell the line, their stamps never go backwards, and
  they sit inside the line's slot. Anything else is treated as line-level.
* The sweep follows the word stamps exactly; the last word ends at the enhanced-LRC closing tag when there is one
  (it used to run on until the next line).
* Settings keep their stored values. "Lyrics animation: Letters / Line" is now "Lyrics highlight: Sweep / Line":
  Sweep follows word timing when the lyrics have it; Line lights whole lines unless "Word-by-word highlighting" is on.

## Fitting inside the island

* **Collapsed**: one line in the pill's text slot. A line that fits is centred and never moves. A longer line scrolls
  inside the slot: with word timing it keeps the sung part in view; without word timing it holds for 1.2 s, then reveals
  the rest so it ends before the next line (presentation only; the line is already fully lit). Edge fades appear only
  on the side that hides text.
* **Expanded**: the current line is at most two lines at a fitted size, previous and next lines one line each in the
  Music tab; in the Lyrics tab every line is clamped to two lines. The island keeps its fixed 540 x 300 size.
* Right-to-left lines are laid out and swept right to left; emoji and combining marks count as one character; CJK
  lines break between characters.

## Developer timing log

Settings > Developer > Playback timing log (off by default, not saved as a setting). While on, the media engine samples
the OS media session every 100 ms and writes a CSV row per reading to VEX's log folder (`...\logs\timing\`):
the player's status (including transitional ones), rate, position, the time the player says that position was valid,
its age, the position VEX derives from it, and the position the UI is extrapolating at that moment. The island adds a
row when it shows each lyric line (index and stamp only, never the text), and the **Line started** button adds a row
when the listener hears a line begin. The log stops itself after 40 000 rows (about an hour).

## Tests

* `tests/lyrics_sync_ui_test.py` (new, 21 checks): line timing against the timestamp, speed is cosmetic, pause and
  seek, track change, line-level vs word-level highlighting, collapsed and expanded fitting for long, CJK, RTL, emoji
  and combining-mark lines, frame cost, duration-aware lookups, and the timing log.
* `crates/vex-core/src/media_timing.rs`: CSV rows, positions, escaping, row limit; `media.rs`: logging does not change
  what reaches the UI. `lyrics.rs`: last-line parsing and rejection of lyrics that run past the track.
* `tests/logic.test.ts`: sung position, reliability rules, graphemes, RTL detection, scroll maths, closing word tag.
* Updated for the new design (the per-letter renderer they tested no longer exists): the letter-structure, letter-sweep
  and per-word `.kw` checks in `tests/ui_test.py` now check one text run, no invented sweep, and a sweep that follows the
  word stamps. `tests/lyrics_layout_test.py` now also requires the unbreakable-word line to fit in the Sweep style
  (stricter than before).

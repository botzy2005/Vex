# Stage 3c: character-by-character karaoke from real word timing

Status: implemented and tested automatically; **not yet physically verified** on the laptop (see the end).

## The problem

The sweep renderer from Stage 3a already did what was asked visually: one text run, a gradient behind
`background-clip: text`, and one CSS variable per frame. But it only switches on when a lyric line has genuine word
timestamps. VEX's only automatic source, LRCLIB, was read through its `syncedLyrics` field, which is line-level. Both
real Windows timing logs (Stage 3b) show `words=0` on every line, so the sweep never ran and every line lit up whole.

## Where real word timing comes from

LRCLIB now stores, next to `syncedLyrics`, a YAML **Lyricsfile** (`lyricsfile` field) with per-word start times and a
`hasWordSync` flag. Both are returned by `/api/get` and `/api/search`. The schema was confirmed against LRCLIB's own
source (`core/src/lyricsfile.rs`, `server/src/routes/*`):

```yaml
lines:
  - text: <line>
    start_ms: 13140
    end_ms: 14571          # optional
    words:                 # optional; present on word-synced uploads
      - { text: "<word> ", start_ms: 13179 }
```

Coverage depends on what the LRCLIB community has uploaded. For example, 5 of 6 LRCLIB records for one popular track
had word timing, but many songs still have line timing only.

Other sources were looked at and not used. Musixmatch word-level lyrics need a paid licence. Spotify's in-app lyrics
need a private API and the user's login cookie. Apple Music syllable lyrics need a subscription token. NetEase and QQ
use unofficial APIs. Aligning lyrics to the audio on the laptop would need loopback capture plus a speech model, with
unproven accuracy over music. None of these is free, sanctioned and accurate, so none is used.

## What changed

### Backend (`crates/vex-core`)
* New `lyricsfile.rs` reads the Lyricsfile with `serde_norway` (a maintained fork of `serde_yaml`). The input is
  capped at 512 KB, and odd scalars are read leniently: one bad field skips its line, never the whole file.
* A line's word timing is used only if all of these hold. Otherwise the line stays line-level.
  * Every word has a start time.
  * The stamps never go backwards.
  * They sit inside the line, allowing 500 ms either side.
  * The words spell the line exactly.
* `merge_word_timing` starts from the record's own `syncedLyrics` and adds enhanced-LRC word tags (`<mm:ss.mmm>`).
  The line's `end_ms` becomes the closing tag, so the last word finishes when singing finishes.
  * Lines whose text matches a Lyricsfile line, in order and within 1 s, keep their stamp and gain word tags.
  * **Stage 3c follow-up (12 Dec):** where LRCLIB's two lists are split or worded differently, the word-timed
    Lyricsfile line is used instead of the synced lines it covers. This only happens where unmatched synced lines
    cover at least half of its duration, and never where it would cut into a line that already has word timing.
    Break lines deep inside it are dropped; break lines near its end, metadata, and lines without word timing stay as
    they were. See "Runtime investigation" below.
  * Lyrics with an `[offset:]` tag stay line-level, because the two clocks could disagree.
  * Lines with several stamps stay line-level.
  * Stage 3b position handling is untouched. Line stamps change only where the Lyricsfile replaces mismatched lines,
    and then by less than 1 s (170 ms at most in the real record tested).
* Record choice (`pick_best`): word timing only breaks ties. A record with a worse duration, title or artist is never
  chosen for having word timing. When the exact `get` match has no word timing, one extra search (free, cached for
  the session) looks for an equally good upload that has it. If that search fails, the exact match is kept.

### Frontend
* `sungShare` (in `sync.ts`) converts the extrapolated playback position into the share of the line that has been
  sung.
  * It is anchored to the real word stamps.
  * Within each word it moves at an even speed across that word's rendered width. The widths come from canvas
    measurement of the same font and weight, as one run, so kerning is preserved and wide letters don't jump.
  * Nothing moves before a word's stamp, and the space before a word lights when that word starts.
  * The old grapheme-based helper (`sungGraphemes`) is kept with its tests.
* **Soft-edge fix:** the edge used to sit 0.6 em ahead of the sung point, so the first letter was partly lit before
  it was sung. Now `--s` (0..1) maps the edge from fully before the text (nothing lit at 0) to fully past it (all lit
  at 1). `--p` is still written, as a percentage, for diagnostics and tests.
* **Lyrics footer:** says "word timing" or "line timing", so a line-only song explains why it does not sweep.
* **Developer timing log:** word-timed line rows now also record `first_word_ms` and `words_end_ms`, which helps check
  word sync from laptop logs.
* **Diagnostics (follow-up):** the backend passes on the LRCLIB record id.
  * The footer's tooltip reads, for example, "LRCLIB record 24154067 · 29 of 30 lines word-timed".
  * The timing log writes a `lyrics` row with source, record, sung lines, word-timed lines and words.
  * `tools/timing_report.py` reports these rows.
  * `cargo run -p vex-core --example merge_lrclib -- record.json` runs any saved LRCLIB record through the real merge.

### Unchanged on purpose
* Stage 3b: `SEEK_TOLERANCE_MS` (250), change detection, extrapolation and the line-change logic. No file under
  `media.rs` / `media_timing.rs` changed.
* Line-level lyrics still light up whole at their timestamp. No speed is invented for them.
* The animation-speed setting only changes the line's fade, never the sweep or line timing.
* Pause, seek, track change and playback rate all follow the position, as before.
* Long collapsed lines still scroll to keep the sung part in view, inside the fixed 400 x 38 pill.

## Runtime investigation on the laptop (12 Dec)

You reported that the sweep was not visible in the installed app. I checked it on the laptop through computer use
(VEX window plus a read-only view of Brave; Spotify is blocked for computer use by policy) and the built-in browser
(LRCLIB's public API).

* **Loser by Tame Impala (Spotify): the sweep works.**
  * The footer said "Lyrics from LRCLIB · word timing", so the frontend had the word timestamps.
  * VEX's exact lookup (album Deadbeat, 223 s) returns LRCLIB record **24154067**. It has `hasWordSync: true` and a
    Lyricsfile with 29 word-timed lines and 185 word stamps.
  * Consecutive captures showed the highlight travelling letter by letter, in the expanded lyrics and in the collapsed
    pill. Example words: "need → neede → needed", "m → me → mes → … → message", "b → be → … → believe → in". It never
    moved backwards.
* **Pal Pal (with Talwiinder) by Afusic: line timing, correctly.** The footer said "line timing". None of the 60
  LRCLIB uploads for the song has word timing, so whole lines are the honest result.
* **Root cause 1: coverage.** Songs without a word-synced LRCLIB upload show no sweep. That is by design, and the
  footer now says so.
* **Root cause 2, a defect, now fixed:** inside word-synced songs, many lines still lit up whole. LRCLIB's
  `syncedLyrics` and its Lyricsfile are often split or worded differently, and exact text matching missed those
  lines. Measured on LRCLIB records for songs in your logs:

  | Song (record) | Sung lines | Exact text match | Same line, worded differently | No equivalent |
  |---|---|---|---|---|
  | We Don't Talk Anymore (7841485) | 78 | 30 | 29 | 19 |
  | Loser (25254413) | 30 | 19 | 10 | 1 |
  | Softcore (17635416) | 43 | 30 | 7 | 6 |
  | No One Noticed (30702623) | 36 | 33 | 3 | 0 |
  | Arz Kiya Hai (32619500) | 53 | 53 | 0 | 0 |

  With the follow-up merge, every word-timed line reaches the UI. On record 24154067, 29 of 29 now get word timing,
  where 26 did before. On the first 20 s of 7841485, where no line matched exactly, all 9 synced lines are now covered
  by 5 word-timed lines. The last line of Loser has no word timing in the Lyricsfile, so it stays line-level.
* **Root cause 3, a defect, now fixed (commit `1c95f4f`):** with the new build installed, The Night We Met (Lord
  Huron) still showed "line timing". The timing log's new `lyrics` row showed why:
  * Spotify reports the song as 205.2 s, and VEX loaded LRCLIB **39523120**, a line-only upload stored as 205 s.
  * 19 word-synced uploads of the same recording (for example **1001685**, album Strange Trails) are stored as 208 s,
    and duration scoring preferred the closer length.
  * The two records' 20 line stamps all agree within 410 ms (median 310 ms).
  * Fix: when the best match has no word timing, `pick_best` takes a word-synced record with an equal title and
    artist match, but only if `same_recording()` holds: at least 80% of sung lines within 600 ms and line counts
    within 20%. A record whose lines are elsewhere (another edit or version) is still never chosen.
  * The real 1001685 excerpt (split words, word `end_ms`, trailing spaces) is a test fixture and merges on every line.
* Captured on the laptop, previous build: **SLOW DANCING IN THE DARK** (Joji, footer "word timing"). The highlight
  moved letter by letter, froze mid-word for about 3.5 s when paused with VEX's own button, and carried on after
  resume.
* Line-only songs seen on the laptop, all genuinely without word timing on LRCLIB: "hate that i made you love me"
  (none of 20 uploads), "Vizhi Veekura", "Jhol", "Pal Pal".
* Real LRCLIB structure is kept as test fixtures: `tests/fixtures/lrclib-24154067-masked.json` and
  `lrclib-7841485-excerpt-masked.json`. Every lyric letter is replaced with x; the structure and every timestamp are
  unchanged. The backend's output for them is committed as `.lrc` files. The Rust tests assert that the backend
  produces exactly those files, and vitest and Playwright parse the same files.
* Pause and resume were captured later on the laptop (see SLOW DANCING IN THE DARK above).

## Visual refinement: the karaoke glow

A soft luminous glow rides the sweep boundary on word-timed lines.

* **How it is drawn:**
  * `SungLine` renders a second, `aria-hidden` copy of the line next to it, in the same box.
  * Font, wrapping, two-line clamp and padding are inherited from the line's container.
  * The text comes from CSS (`content: attr(data-text)`), so it adds no DOM text.
  * Its glyphs are transparent: only a halo shows (four text shadows: a white core at 2 px and 6 px, and a bloom at
    12 px and 20 px), and only on this copy.
  * A mask keeps the halo to a band around the boundary: strongest just behind it, fading over 1.2 em behind it, and
    gone 0.3 em ahead of it. The copy is padded by 0.6 em on every side (cancelled for layout by a negative margin) so
    the bloom fades out on its own instead of ending at the edge of the text box.
  * The letters crossing the boundary also brighten toward the glow tint: a stop in the sweep's own gradient
    behind the boundary.
* **Colour (refined 12 Dec after "it looks yellowish and not bright enough"):**
  * Root cause of the yellow: nothing in VEX was hardcoded yellow. The laptop uses the Ember accent preset
    (`#fb923c`, orange), and the first glow mixed 60–65% of the accent into both the glow tint and the halo. Orange over
    near-white text reads as peach or amber. An album-art accent behaved the same way, and the small 3 px / 7 px halo
    made it look weak.
  * Now, on the dark theme, the core of the glow and the boundary letters are white (the `--rgb-white` token), and the
    accent only tints the outer bloom (30% accent). The glow reads as light, while still taking a hint of the accent or
    album art.
  * On the light theme a white glow would vanish, so the bloom uses the accent there, at 80% strength.
  * Text contrast is unchanged: the visible glyphs keep their colours, apart from the boundary letters brightening.
* **Notchify reference (inspected 12 Dec, pixels read from the live karaoke demo canvas on notchify.app):**
  * Sung text is pure white (255,255,255); text still to come is translucent.
  * The glow is a neutral white bloom on the one or two letters at the boundary, roughly a third of a letter height
    in radius. It adds about 25–30 luminance below the text, around two letters wide.
  * Letters already sung are crisp white without a halo.
  * The demo's player card is purple/pink rather than black, so it was not seen against a black island.
  * VEX's refined glow follows the same idea: a white, local bloom at the boundary that fades behind it.
* **Timing:** the glow reads the same `--s` as the sweep, so it cannot drift from it. Its strength `--g` comes from
  `glowStrength()`, which uses the word timestamps and the playback position only:
  * 0 before the first word;
  * rising over 120 ms of playback;
  * 1 while the words are sung;
  * settling to 0 over 600 ms after the last word ends.
* **Unaffected by animation and idle states:**
  * Pausing freezes it: no updates while paused or while the island is hidden, since the frame loop stops.
  * The animation-speed setting never moves it.
* **Collapsed pill:** the glow copies the line's scroll transform and is clipped like the line, so it stays inside
  the island.
* **Line-level lyrics:** no glow layer is created. Whole lines light as before.
* **Before and after:** `vex-glow-before-after.png`, plus a test-browser GIF of the glow crossing a word, were sent
  with the commit report.

Glow tests:
* **vitest (`glowStrength`):** off before the first word, the rise, on while sung, the settle (including without a
  closing tag), position-only, and no glow for line-level lyrics.
* **Playwright (`karaoke_ui_test.py`):**
  * the glow layer exists only on word-timed lines, adds no text, and the visible text has no shadow;
  * the glow's `--s` equals the sweep's at seven positions, and its glyph box (inside its padding) matches the line's;
  * its strength follows playback: rising at the first word, about 0.5 at 300 ms after the last word, 0 at 700 ms;
  * **pixels: over 90% of the glow lies within 3 em behind to 1 em ahead of the boundary, and none remains once the
    line is sung**;
  * **pixels, with the orange Ember accent on the dark theme: the glow adds clearly visible light (the brightest pixel
    gains over 60 luminance) and its 40 brightest pixels are near-white (channel spread under 40, red minus blue under
    25)**;
  * it ignores the speed setting, makes no style updates while paused, and moves on after resume;
  * on a wrapped two-line panel line it lines up fragment by fragment, and on the scrolling pill line it copies the
    transform and stays inside the island.
* **Mutation check:** removing the band mask fails the pixel check, with only 29% of the glow near the boundary.
* **Mutation check (colour):** with the first glow's CSS, the colour check fails: its core measured about
  (115, 85, 64), chroma 67, which is the amber seen on the laptop.

## Glow drop-outs on word-synced songs (16 Dec)

Reported from the laptop: even on songs with word timing, the glow sometimes disappeared in the Music panel.

* **What the 12 Dec laptop timing log showed** (real `lyrics` rows). Several word-synced songs had lines that reached
  the renderer without word timing, and those lines get no sweep and no glow:

  | Song | LRCLIB record | Word-timed lines |
  |---|---|---|
  | The One That Got Away | 34325089 | 29 of 55 |
  | SLOW DANCING IN THE DARK | 66256 | 28 of 37 |
  | 4 Raws | 22677915 | 48 of 63 |
  | Faint | 1202846 | 41 of 47 |
  | Chemtrails Over The Country Club | 31403 | 46 of 48 |
  | Phantom | 22729563 | 47 of 48 |

* **The records themselves** (fetched from LRCLIB in the laptop's browser, letters masked before leaving it). Every
  Lyricsfile line of all six records carries word timing; for example, 55 of 55 for 34325089. So VEX was losing real
  timing.
* **Root cause: two thresholds that disagreed.**
  * The backend merge pairs a synced line with the Lyricsfile line of the same text when their stamps differ by up to
    `LINE_MATCH_MS` = 1000 ms. It keeps the synced stamp and attaches the Lyricsfile's word stamps.
  * The renderer (`hasReliableWords`) only trusted words starting within 500 ms of the line's stamp.
  * In 34325089 the two lists disagree by 0.5–1.0 s on 26 lines. All 26 were merged with word timing and then
    discarded by the renderer, leaving exactly the 29 the laptop logged. Running the real merge on the masked record
    and the real frontend validation reproduces 29 of 55.
  * Chemtrails' two missing lines have the same cause.
* **Fix.**
  * The renderer accepts word stamps up to `WORD_SLOT_SLACK_MS` = 1000 ms outside their line's slot, the same
    tolerance the backend pairs with. Words are never moved.
  * A Rust test reads `WORD_SLOT_SLACK_MS` from `sync.ts` and fails if it is ever below `LINE_MATCH_MS`. It also checks
    that merged word stamps of four real records stay within it.
  * Line activation is unchanged (Stage 3b): such a line becomes active at its synced stamp with its first words
    already lit, and glows at once.
* **Genuine source problems, not changed.**
  * 4 Raws: the Lyricsfile squashes the last chorus into a few seconds (words 7–20 ms apart, around 126–142 s), while the
    synced lyrics put it at 107–131 s.
  * SLOW DANCING IN THE DARK: the Lyricsfile's intro is about 9 s away from the synced lines.
  * Neither can be paired with the synced lines, so they stay line-level. No timing is invented.
* **Line changes.** The glow used to rise from zero over 120 ms on every new line, even when the singing ran straight
  on. It now starts at the level the previous line's glow had settled to (`previousWordsEndMs` / `carryFromMs`), so
  there is no dip.
  * The One That Got Away has 2 such straight-on changes, and Loser 13.
  * After a real pause in the singing, the glow still rises from where it had settled.
* **Diagnostics (developer timing log).**
  * The `lyrics` row now gives the causes for lines without usable word timing, for example
    `no_word_timing=before_line:26`.
  * Each surface (`pill`, `music`, `lyrics`) writes a `glow` row whenever its glow changes:
    `surface=music line_ms=… state=visible|frozen|absent reason=… g=… s=… playing=…`.
  * The renderer checks what it actually drew: the glow element, its halo and box, its opacity and its ancestors'
    opacity, every clipping box between the boundary and the island, the element on top at the boundary, and the
    contrast of the glow core against the island surface.
  * Reasons:
    * Glow not meant to show: `line_level`, `no_word_timing`, `sweep_off`, `before_first_word`, `line_sung`,
      `island_hidden`.
    * Paused: `paused`, logged with the state `frozen`.
    * Moments: `fading_in:<element>`, `scrolling_into_view`.
    * Faults: `invalid_word_timing:<problem>`, `not_rendered`, `opacity_zero:<element>`, `clipped`, `covered:<element>`,
      `low_contrast:<ratio>`.
  * Nothing is checked while the log is off. While it is on, checks run at most every 250 ms, and a row is written
    only on change.
  * `tools/timing_report.py` lists glow rows per surface and separates absences that are by design from faults.
* **Not caused by any glow code path.** The pixel sweeps through the real records found no drop-out from the gradient
  mask, overlay stacking, theme or album-art colours, short words, pause/resume or seeking. They also confirmed the two
  causes above.

## Tests

| Layer | New / changed |
|---|---|
| Rust (`lyricsfile.rs`) | 11 tests. Covered: <br>• reading the format, including LRCLIB's stored shape with 10 ms synced stamps; <br>• merging, with every line stamp kept; <br>• untrustworthy words dropped: backwards, misspelled, untimed, outside the line, tag-like; <br>• lines without word arrays; <br>• matching by text and nearby time, in order; <br>• repeated-stamp lines; <br>• YAML scalars; <br>• `[offset:]`, including multi-byte lines; <br>• oversized input; <br>• stamp format. |
| Rust (`lyrics.rs`) | 7 tests. Covered: <br>• word timing attached from an exact match with no extra request; <br>• an equally good word-synced upload preferred; <br>• a worse match never taken for word timing; <br>• a failed extra search keeps the exact match; <br>• broken YAML falls back to line-level; <br>• unexpected field types don't break a record; <br>• tie-breaking. <br><br>Changed: `exact_match_wins_and_is_cached` now expects the one extra word-timing search. Its cache assertion is unchanged. |
| vitest (`tests/karaoke.test.ts`) | 11 tests. Covered: <br>• unlit before the first word and fully lit at the closing tag; <br>• even speed across a word's width; <br>• the space lights when the next word starts; <br>• the share is monotonic, bounded and deterministic; <br>• no closing tag; <br>• line-level gets no sweep; <br>• leading spaces; <br>• the backend's merged format parses with unchanged line stamps. |
| Playwright (`tests/karaoke_ui_test.py`) | 18 checks. Covered: <br>• footer caption; <br>• one text run; <br>• **the sweep reaches each word's first letter at its stamp, measured against real DOM letter positions**; <br>• **halfway in time is halfway across the word, using a deliberately uneven word "WWiii"**; <br>• 20+ distinct, never-decreasing positions within one word while playing; <br>• **pixels: nothing lit before the first word, sung part lit, rest dim**; <br>• pause freezes; <br>• seek back rewinds; <br>• **2x playback follows the faster position**; <br>• speed setting never moves the sweep; <br>• lyrics offset shifts the sweep like the lines; <br>• RTL sweeps from the right; <br>• Line style off; <br>• line-only song (whole lines, "line timing"); <br>• track changes; <br>• collapsed pill fit; <br>• no page errors. |
| Playwright (`lyrics_sync_ui_test.py`) | The timing-log check also asserts `words=1 first_word_ms=… words_end_ms=…` for a word-timed line. |
| Follow-up (12 Dec) | **Rust:** <br>• real record 24154067: 29 of 29 word-timed lines; only the three reworded lines change stamp; <br>• real excerpt of 7841485: differently split lines are word-timed throughout; <br>• replacement rules: coverage needed, nothing inserted where synced has no line, breaks deep inside dropped and near the end kept, never cutting into a word-timed line; <br>• the record id travels to the UI through the real client. <br><br>**vitest:** <br>• both real merged files parse with every word line reliable; <br>• the sweep only ever moves forward through every line; <br>• `wordTimingSummary`. <br><br>**Playwright:** <br>• all 29 word-timed lines of the real record sweep halfway through their words; <br>• footer tooltip with the record id; <br>• `lyrics` row in the timing log. <br><br>**Analyser:** <br>• `lyrics` rows. |

Mutation checks: two checks were confirmed to fail when the old behaviour was put back, then pass again with the fix.

* Restoring the old soft edge fails the pixel check: something was lit at 565 against a fully lit 647 before singing
  started.
* Restoring even-per-letter timing fails the halfway check ("WWiii": 27.9 px against 18.2 px).

## Verification (automated only)

* Local, on commit `9681572`:
  * Playwright: 32 of 32 suites, 823 of 823 checks.
  * vitest: 393 passed.
  * `tsc`: clean.
  * Rust: `cargo test --workspace` 542 passed, including `vex-core` 353 and both Stage 3b regression tests.
* Windows CI 48882634933 succeeded. It ran typecheck, vitest, the Rust workspace and the media smoke test, and built
  the installer (artifact `vex-windows-installer`).
* Android CI 48882635039 succeeded: unit tests and APK, run because `Cargo.lock` changed.
* Stage 3b code is unchanged: `media.rs`, `media_timing.rs`, `hooks.ts`, `useLyrics.ts` and `lrc.ts` have no diff
  since `c4643d6`, and `SEEK_TOLERANCE_MS` is still 250.

## Known limitations

* **Coverage:** word timing exists only where LRCLIB has a word-synced upload of the same recording, matched by
  duration. Other songs fall back to whole lines and say "line timing"; for example, no upload of "Pal Pal" has word
  timing.
* **Text from the Lyricsfile:** where a word-timed Lyricsfile line replaces differently worded synced lines, its own
  wording is shown (for example "favour" instead of "favor"). Both come from the same LRCLIB record.
* **Precision inside a word:** within a word, the highlight is interpolated across its width between two genuine
  stamps. LRCLIB has no syllable or letter timing, so this interpolation is the finest honest resolution available.
* **Accuracy of the word stamps:** they are only as accurate as the uploader's work. VEX cannot check them against the
  audio.
* **Soft edge:** the 0.6 em soft edge sits on the sung point but leans up to ±0.3 em at the very start and end of a
  line, so that nothing is lit at 0 and everything is lit at 1. This is cosmetic.
* **Wrapped lines:** when an active line wraps onto two lines in the expanded view, the collapsed space at the wrap can
  shift the sweep on the second line by up to one space width.
* **Not supported:** lyrics with an `[offset:]` tag, and lines that carry several timestamps, stay line-level.

## Still needs the laptop (not performed; CI does not count)

* Glow drop-out fix (16 Dec): play The One That Got Away with the timing log on. The `lyrics` row should read
  `word_lines=55`, and the Music panel should glow on every sung line. Turn the log on whenever the glow seems to
  vanish: the `glow` rows say why.

* Play a song whose lyrics footer says "word timing" in Spotify and in a browser. The highlight should travel letter
  by letter with the singer, with no visible stepping, in both the collapsed pill and the expanded lyrics.
* Pause, resume, seek back and change track mid-line: the sweep follows at once, and the Stage 3b checks still hold:
  * Brave resume: no line jumping ahead and back.
  * Spotify restart while paused: the first line shows before Play.
* A song that says "line timing": whole lines, no sweep.
* Smoothness on WebView2 at the laptop's refresh rate, and CPU use while sweeping.
* The glow on the laptop: soft and local to the boundary, smooth, not neon, in the dark and light themes, and with
  album-art accents.
* Optional: record a timing log while singing along, and press **Line started** at word-timed lines. The log now
  carries `first_word_ms` / `words_end_ms` for comparison.

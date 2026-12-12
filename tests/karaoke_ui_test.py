"""Stage 3c: character-by-character karaoke sweep from real word timing. Run against `npm run dev` (test backend).

The lyrics below use the exact enhanced-LRC format the backend produces when it merges LRCLIB's Lyricsfile word
timing into the line-level lyrics (crates/vex-core/src/lyricsfile.rs). Text is made-up placeholder text."""
import io
import re
import sys
from pathlib import Path
from PIL import Image
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
WORDY = (
    "[00:05.00]Plain opening line\n"
    "[00:10.000]<00:10.000>WWiii <00:10.800>words <00:11.600>sweep <00:12.400>across<00:13.600>\n"
    "[00:20.00]Another plain line\n"
    "[00:25.000]<00:25.000>مرحبا <00:26.000>بالعالم<00:27.000>\n"
    "[00:30.00]End\n"
)
TEXT = "WWiii words sweep across"  # "WWiii": very uneven letter widths, so even-per-letter timing would be visibly off
WORD_STARTS = [(10000, "WWiii"), (10800, "words"), (11600, "sweep"), (12400, "across")]
LINE_END = 13600
PLAIN = "[00:01.00]Only line timing here\n[00:06.00]Second plain line\n"
# A real LRCLIB record (24154067) as the backend emits it, lyric letters masked; produced and checked by the Rust tests.
REAL = (Path(__file__).parent / "fixtures" / "lrclib-24154067-merged.lrc").read_text(encoding="utf-8")


def stamp_ms(s):
    m, rest = s.split(":")
    return int(m) * 60000 + round(float(rest) * 1000)


REAL_WORD_LINES = []  # (line start, first word, sweep end) for every word-tagged line
_stamped = [l for l in REAL.splitlines() if l.startswith("[")]
for i, l in enumerate(_stamped):
    if "<" not in l:
        continue
    tags = [stamp_ms(t) for t in re.findall(r"<(\d+:\d+\.\d+)>", l)]
    nxt = stamp_ms(_stamped[i + 1][1:_stamped[i + 1].index("]")]) if i + 1 < len(_stamped) else tags[-1]
    REAL_WORD_LINES.append((stamp_ms(l[1:l.index("]")]), tags[0], min(tags[-1], nxt)))
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:700])


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 900, "height": 480})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
    pg.evaluate("()=>localStorage.removeItem('islet-test-settings')"); pg.reload(); pg.wait_for_selector('[data-testid="island"]')
    isl = pg.locator('[data-testid="island"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    big = lambda: pg.locator('[data-testid="lyric-active"] [data-testid="sung-line"]')
    small = lambda: pg.locator('[data-testid="compact-lyric"] [data-testid="sung-line"]')
    reply = lambda lrc: pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", lrc)

    def at(ms, status="paused", title="Sweep Song", rate=1, wait=300):
        pg.evaluate("a=>window.__harness.setSession({title:a[2], artist:'The Testers', durationMs:200000, positionMs:a[0], status:a[1], playbackRate:a[3]})", [ms, status, title, rate])
        pg.wait_for_timeout(wait)

    def s_of(loc):
        v = loc.evaluate("e => e.style.getPropertyValue('--s')")
        return float(v) if v else None

    reply(WORDY)
    at(0)
    isl.hover(); pg.wait_for_timeout(900)
    T("tab-lyrics").click(); pg.wait_for_timeout(400)

    # ---------------------------------------------------------------- source and fallback
    def caption_word():
        at(10500)
        expect(T("lyrics-timing")).to_have_attribute("data-kind", "word")
        expect(T("lyrics-timing")).to_contain_text("word timing")
    check("lyrics with LRCLIB word timing say so in the footer", caption_word)

    def word_line_sweeps_as_one_run():
        at(10500)
        assert big().get_attribute("data-mode") == "sweep"
        assert big().evaluate("e => e.children.length") == 0, "split into elements"
        assert big().evaluate("e => e.getClientRects().length") == 1, "test line should be one visual line"
    check("a word-timed line sweeps as one text run", word_line_sweeps_as_one_run)

    def plain_line_in_word_doc_is_whole():
        at(6000)
        assert big().get_attribute("data-mode") == "line"
        assert s_of(big()) is None
    check("a line without word timing in the same song lights as a whole", plain_line_in_word_doc_is_whole)

    # ---------------------------------------------------------------- the sweep follows the real words
    def dom_x(char_index):
        return big().evaluate("""(e, i) => { const r = document.createRange(); const n = e.firstChild;
            r.setStart(n, i); r.setEnd(n, i + 1); return r.getBoundingClientRect().left - e.getBoundingClientRect().left; }""", char_index)

    def width():
        return big().evaluate("e => e.getBoundingClientRect().width")

    def word_starts_match_letters():
        text = TEXT
        for ms, word in WORD_STARTS:
            at(ms + 1)
            x = dom_x(text.index(word))
            got = s_of(big()) * width()
            assert abs(got - x) <= 2.5, f"{word}: sweep at {got:.1f}px, letter at {x:.1f}px"
        at(LINE_END)
        assert s_of(big()) == 1, "not fully lit when the line's singing ends"
        at(WORD_STARTS[0][0])
        assert s_of(big()) == 0, "lit before the first word"
    check("the sweep reaches each word's first letter at that word's timestamp (real layout and kerning)", word_starts_match_letters)

    def mid_word_inside_the_word():
        text = TEXT
        for (ms, word), (nxt, _) in zip(WORD_STARTS, WORD_STARTS[1:] + [(LINE_END, "")]):
            at((ms + nxt) // 2)
            x0 = dom_x(text.index(word)); x1 = dom_x(text.index(word) + len(word) - 1) + 1
            got = s_of(big()) * width()
            end = big().evaluate("(e, i) => { const r = document.createRange(); r.setStart(e.firstChild, i); r.setEnd(e.firstChild, i + 1); return r.getBoundingClientRect().right - e.getBoundingClientRect().left; }", text.index(word) + len(word) - 1)
            assert x0 < got < end, f"{word}: {got:.1f}px outside {x0:.1f}..{end:.1f}"
            assert abs(got - (x0 + end) / 2) <= 2.5, f"{word}: halfway in time is not halfway across ({got:.1f} vs {(x0 + end) / 2:.1f})"
    check("halfway through a word's time the sweep is halfway across that word", mid_word_inside_the_word)

    def progressive_while_playing():
        at(10790, status="paused")
        samples = pg.evaluate("""() => new Promise((done) => {
          window.__harness.setSession({title:'Sweep Song', artist:'The Testers', durationMs:200000, positionMs:10800, status:'playing'});
          const out = []; const t0 = performance.now();
          const tick = () => { const e = document.querySelector('[data-testid=lyric-active] [data-testid=sung-line]');
            out.push(parseFloat(e.style.getPropertyValue('--s')) || 0);
            if (performance.now() - t0 < 760) requestAnimationFrame(tick); else done(out); };
          requestAnimationFrame(tick); })""")
        assert all(b >= a for a, b in zip(samples, samples[1:])), "went backwards"
        distinct = len(set(round(v, 4) for v in samples))
        assert distinct >= 20, f"only {distinct} distinct positions in one word: it jumps instead of travelling"
        steps = [b - a for a, b in zip(samples, samples[1:]) if b > a]
        assert max(steps) < 0.03, f"a single frame moved {max(steps):.3f} of the line"
    check("while playing, the highlight travels smoothly through a word (many small steps, never backwards)", progressive_while_playing)

    # ---------------------------------------------------------------- what is actually painted
    def contrast_columns():
        png = big().screenshot()
        img = Image.open(io.BytesIO(png)).convert("RGB")
        w, h = img.size
        px = img.load()
        bg = px[0, 0]
        cols = []
        for x in range(w):
            cols.append(max(sum(abs(c - d) for c, d in zip(px[x, y], bg)) for y in range(h)))
        return cols

    def painted():
        at(LINE_END + 100); lit = max(contrast_columns())
        at(WORD_STARTS[0][0]); cols0 = contrast_columns()
        assert max(cols0) < lit * 0.75, f"something is fully lit before singing starts ({max(cols0)} vs lit {lit})"
        at(12000)  # halfway through "sweep"
        cols = contrast_columns(); n = len(cols)
        left = max(cols[: n // 4]); right = max(cols[-n // 4:])
        assert left > lit * 0.85, f"sung part not lit ({left} vs {lit})"
        assert right < lit * 0.75, f"unsung part lit ({right} vs {lit})"
    check("pixels: nothing lit before the first word (no half-lit first letter), sung part lit, rest dim", painted)

    # ---------------------------------------------------------------- playback behaviour
    def pause_freezes():
        at(11000)
        s0 = s_of(big()); pg.wait_for_timeout(700)
        assert s_of(big()) == s0
    check("pause freezes the sweep", pause_freezes)

    def seek_back_rewinds():
        at(12900); hi = s_of(big())
        at(10200); lo = s_of(big())
        assert lo < hi and lo < 0.15, (lo, hi)
    check("seeking back rewinds the sweep", seek_back_rewinds)

    def rate_two():
        at(10000, wait=200)
        got = pg.evaluate("""() => new Promise((done) => {
          const t0 = Date.now();
          window.__harness.setSession({title:'Sweep Song', artist:'The Testers', durationMs:200000, positionMs:10000, positionUpdatedAt:t0, status:'playing', playbackRate:2});
          setTimeout(() => requestAnimationFrame(() => { const e = document.querySelector('[data-testid=lyric-active] [data-testid=sung-line]');
            done([parseFloat(e.style.getPropertyValue('--s')), Date.now() - t0]); }), 600); })""")
        s_play, d = got
        at(10000 + 2 * d - 60); lo = s_of(big())
        at(10000 + 2 * d + 60); hi = s_of(big())
        at(10000 + d + 60); slow = s_of(big())
        assert lo - 1e-4 <= s_play <= hi + 1e-4, f"at 2x: {s_play:.4f} not in {lo:.4f}..{hi:.4f}"
        assert s_play > slow, "the sweep ignored the playback rate"
    check("at 2x playback the sweep follows the faster position", rate_two)

    def speed_is_cosmetic():
        vals = []
        for speed in (0.25, 1, 3):
            pg.evaluate("s=>window.__harness.patchSettings({music:{lyricsAnimationSpeed:s}})", speed); pg.wait_for_timeout(200)
            at(11900); vals.append(s_of(big()))
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsAnimationSpeed:1}})")
        assert vals[0] == vals[1] == vals[2], vals
    check("the animation-speed setting never moves the sweep", speed_is_cosmetic)

    def offset_shifts_timing():
        at(11500); ref = s_of(big())
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsOffsetMs:500}})"); pg.wait_for_timeout(200)
        at(12000); shifted = s_of(big())
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsOffsetMs:0}})"); pg.wait_for_timeout(200)
        assert abs(shifted - ref) < 1e-4, (ref, shifted)
    check("the lyrics offset setting shifts the sweep exactly like the lines", offset_shifts_timing)

    def rtl_words():
        at(25500); a = s_of(big())
        at(26500); c = s_of(big())
        assert big().get_attribute("data-mode") == "sweep" and big().get_attribute("data-rtl") == "true"
        assert 0 < a < c < 1, (a, c)
        bg = big().evaluate("e => getComputedStyle(e).backgroundImage")
        assert "270deg" in bg or "to left" in bg, bg
    check("right-to-left word-timed lines sweep from the right", rtl_words)

    def line_off_setting():
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsStyle:'line', karaoke:false}})"); pg.wait_for_timeout(250)
        at(11000)
        assert big().get_attribute("data-mode") == "line"
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsStyle:'letters', karaoke:true}})"); pg.wait_for_timeout(250)
    check("'Line' style with word-by-word off still lights whole lines", line_off_setting)

    # ---------------------------------------------------------------- line-only songs
    def line_only_song():
        reply(PLAIN)
        at(2000, title="Plain Song", wait=500)
        expect(big()).to_have_text("Only line timing here")
        assert big().get_attribute("data-mode") == "line"
        assert s_of(big()) is None
        expect(T("lyrics-timing")).to_have_attribute("data-kind", "line")
        expect(T("lyrics-timing")).to_contain_text("line timing")
        c = big().evaluate("e => getComputedStyle(e).color")
        assert not c.endswith(", 0)"), c
        reply(WORDY)
    check("a song with only line timing: whole lines, labelled 'line timing', no invented sweep", line_only_song)

    def track_change_resets():
        at(12000, title="Sweep Song", wait=500)
        expect(big()).to_contain_text("WWiii words")
        reply(PLAIN)
        at(2000, title="Plain Song", wait=500)
        assert big().get_attribute("data-mode") == "line"
        reply(WORDY)
        at(12000, title="Sweep Song", wait=500)
        assert big().get_attribute("data-mode") == "sweep"
    check("track changes switch between word and line timing cleanly", track_change_resets)

    # ---------------------------------------------------------------- a real LRCLIB record
    def real_record_sweeps_everywhere():
        pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB', recordId:24154067})", REAL)
        at(88200, title="Loser", wait=700)
        expect(T("lyrics-timing")).to_have_attribute("title", "LRCLIB record 24154067 · 29 of 30 lines word-timed")
        assert len(REAL_WORD_LINES) == 29, len(REAL_WORD_LINES)
        for start, first, end in REAL_WORD_LINES:
            at((first + end) // 2, title="Loser", wait=120)
            assert big().get_attribute("data-mode") == "sweep", f"line at {start} ms does not sweep"
            s = s_of(big())
            assert s is not None and 0 < s < 1, f"line at {start} ms: share {s} halfway through its words"
    check("a real word-synced LRCLIB record: every one of its 29 word-timed lines sweeps (record id in the footer)", real_record_sweeps_everywhere)

    def lyrics_row_in_timing_log():
        sp = ctx.new_page(); sp.goto(BASE + "/settings.html"); sp.wait_for_selector('[data-testid="settings"]')
        sp.locator('[data-testid="page-developer"]').click(); sp.wait_for_timeout(300)
        sp.locator('[data-testid="timing-toggle"]').click(); sp.wait_for_timeout(300)
        at(88200, title="Loser (again)", wait=700)
        rows = [e for e in pg.evaluate("window.__harness.timingEvents") if e["kind"] == "lyrics"]
        assert any(e["note"] == "source=LRCLIB record=24154067 lines=30 word_lines=29 words=185" for e in rows), rows
        sp.locator('[data-testid="timing-toggle"]').click(); sp.wait_for_timeout(300)
        sp.close()
        reply(WORDY)
    check("the developer timing log records which LRCLIB record was loaded and how much of it is word-timed", lyrics_row_in_timing_log)

    # ---------------------------------------------------------------- collapsed island
    def compact_fits():
        pg.mouse.move(5, 450); pg.wait_for_timeout(1800)
        at(12000)
        assert small().get_attribute("data-mode") == "sweep"
        box = isl.bounding_box(); cl = T("compact-lyric").bounding_box()
        assert round(box["height"]) == 38 and round(box["width"]) == 400, box
        assert cl["x"] >= box["x"] - 0.5 and cl["x"] + cl["width"] <= box["x"] + box["width"] + 0.5, (cl, box)
        assert cl["height"] <= 21, cl
        assert 0 < s_of(small()) < 1
    check("collapsed island: the sweep runs inside the fixed 400 x 38 pill", compact_fits)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} karaoke checks passed")
sys.exit(0 if all(results) else 1)

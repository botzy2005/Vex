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
LONGW = ("[00:01.000]<00:01.000>Somewhere <00:02.000>beyond <00:03.000>the <00:03.500>neon <00:04.000>skyline <00:05.000>we "
         "<00:05.500>keep <00:06.000>running <00:07.000>through <00:08.000>the <00:08.500>endless <00:09.500>night<00:11.000>\n"
         "[00:14.00]Afterwards\n")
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

    # ---------------------------------------------------------------- the glow that rides the sweep
    glow = lambda: pg.locator('[data-testid="lyric-active"] [data-testid="sung-glow"]')

    # the glow box carries padding (room for the bloom inside its mask); its glyphs sit in the content box
    GLYPH_RECTS = """e => { const cs = getComputedStyle(e); const n = (v) => parseFloat(v) || 0;
        const t = n(cs.paddingTop), b = n(cs.paddingBottom), l = n(cs.paddingLeft), r = n(cs.paddingRight);
        const rs = [...e.getClientRects()];  // padding is sliced: left on the first fragment, right on the last
        return rs.map((q, i) => { const dl = i === 0 ? l : 0, dr = i === rs.length - 1 ? r : 0;
            return [q.x + dl, q.y + t, q.width - dl - dr, q.height - t - b]; }); }"""

    def g_of(loc):
        v = loc.evaluate("e => e.style.getPropertyValue('--g')")
        return float(v) if v else None

    def glow_only_on_word_lines():
        at(11000)
        assert glow().count() == 1
        assert glow().evaluate("e => e.parentElement.getAttribute('aria-hidden')") == "true"
        assert glow().evaluate("e => e.textContent") == "", "the glow adds DOM text"
        assert big().evaluate("e => getComputedStyle(e).textShadow") == "none", "the visible text has a shadow"
        at(6000)  # a line without word timing in the same song
        assert glow().count() == 0
    check("the glow exists only on word-timed lines, adds no text, and the visible text gets no shadow", glow_only_on_word_lines)

    def glow_reads_the_sweep():
        for ms in (10000, 10400, 11100, 11900, 12700, 13300, 13600):
            at(ms)
            assert glow().evaluate("e => e.style.getPropertyValue('--s')") == big().evaluate("e => e.style.getPropertyValue('--s')"), ms
        r1, r2 = big().evaluate(GLYPH_RECTS), glow().evaluate(GLYPH_RECTS)
        assert len(r1) == len(r2) == 1, (r1, r2)
        assert all(abs(p - q) < 0.6 for p, q in zip(r1[0], r2[0])), (r1, r2)
    check("the glow uses the sweep's own position and sits exactly on the line's glyphs", glow_reads_the_sweep)

    def glow_strength_follows_playback():
        at(9900); assert glow().count() == 0, "glow before its line"
        at(10000); assert g_of(big()) == 0, g_of(big())  # the first word starts exactly here
        at(10060); assert abs(g_of(big()) - 0.5) < 0.01, g_of(big())  # rising
        at(11000); assert g_of(big()) == 1 and g_of(glow()) == 1
        at(13600 + 300); assert 0.4 < g_of(glow()) < 0.6, g_of(glow())
        at(13600 + 700); assert g_of(glow()) == 0, g_of(glow())
        assert glow().evaluate("e => getComputedStyle(e).opacity") == "0"
    check("glow strength follows playback: off before the first word, on while sung, settles after the last word", glow_strength_follows_playback)

    def column_diff():
        on = Image.open(io.BytesIO(pg.locator('[data-testid="lyric-active"]').screenshot())).convert("RGB")
        glow().evaluate("e => e.parentElement.style.visibility = 'hidden'")
        off = Image.open(io.BytesIO(pg.locator('[data-testid="lyric-active"]').screenshot())).convert("RGB")
        glow().evaluate("e => e.parentElement.style.visibility = ''")
        w, h = on.size; a, b = on.load(), off.load()
        return [sum(sum(abs(p - q) for p, q in zip(a[x, y], b[x, y])) for y in range(h)) for x in range(w)]

    def glow_is_local_to_the_boundary():
        at(12100)  # a third of the way into "sweep"
        cols = column_diff()
        host = pg.locator('[data-testid="lyric-active"]').bounding_box(); r = big().bounding_box()
        head = r["x"] - host["x"] + s_of(big()) * r["width"]
        em = float(big().evaluate("e => parseFloat(getComputedStyle(e).fontSize)"))
        total = sum(cols); assert total > 0, "no glow drawn"
        near = sum(c for x, c in enumerate(cols) if head - 3 * em <= x <= head + 1 * em)
        assert near / total > 0.9, f"only {near / total:.0%} of the glow is near the boundary"
        centre = sum(x * c for x, c in enumerate(cols)) / total
        assert head - 2 * em < centre < head + 0.5 * em, (centre, head, em)
        at(13600 + 800)
        assert sum(column_diff()) == 0, "the glow did not settle"
    check("pixels: the glow is concentrated at the sweep boundary and settles once the line is sung", glow_is_local_to_the_boundary)

    def glow_is_bright_and_neutral_with_a_warm_accent():
        # the reported bug: with the orange Ember accent the glow read as yellow/peach and dim. On the dark island the
        # light at the boundary must be near-white (the accent may only tint the outer bloom) and clearly add light.
        pg.evaluate("()=>window.__harness.patchSettings({appearance:{accentSource:'custom', customAccent:'#fb923c', theme:'dark'}})")
        pg.wait_for_timeout(300)
        at(12100)
        on = Image.open(io.BytesIO(pg.locator('[data-testid="lyric-active"]').screenshot())).convert("RGB")
        glow().evaluate("e => e.parentElement.style.visibility = 'hidden'")
        off = Image.open(io.BytesIO(pg.locator('[data-testid="lyric-active"]').screenshot())).convert("RGB")
        glow().evaluate("e => e.parentElement.style.visibility = ''")
        w, h = on.size; a, b = on.load(), off.load()
        lum = lambda p: 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
        lit = sorted(((lum(a[x, y]) - lum(b[x, y]), a[x, y]) for x in range(w) for y in range(h)), reverse=True)
        added = [d for d, _ in lit if d > 0]
        assert sum(added) > 4000, f"the glow adds too little light ({sum(added):.0f})"
        assert lit[0][0] > 60, f"the brightest glow pixel only gains {lit[0][0]:.0f} luminance"
        core = [p for d, p in lit[:40]]
        chroma = max(max(p) - min(p) for p in core)
        warm = sum(p[0] - p[2] for p in core) / len(core)
        assert chroma < 40 and warm < 25, f"the glow core is tinted (chroma {chroma}, red-blue {warm:.0f}): {core[:5]}"
        pg.evaluate("()=>window.__harness.patchSettings({appearance:{accentSource:'custom', customAccent:'#a5b4fc', theme:'dark'}})")
        pg.wait_for_timeout(300)
    check("pixels: with the orange Ember accent the glow core is bright and near-white, not yellow", glow_is_bright_and_neutral_with_a_warm_accent)

    def glow_moves_with_playback_not_animation():
        at(11000); x1 = s_of(glow())
        at(12500); x2 = s_of(glow())
        assert x2 > x1, (x1, x2)
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsAnimationSpeed:3}})"); pg.wait_for_timeout(200)
        at(12500); assert s_of(glow()) == x2 and g_of(glow()) == 1
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsAnimationSpeed:1}})"); pg.wait_for_timeout(200)
        # paused: no updates at all
        at(12000)
        changes = glow().evaluate("""e => new Promise((done) => { let n = 0; const o = new MutationObserver(() => n++);
            o.observe(e, { attributes: true }); setTimeout(() => { o.disconnect(); done(n); }, 800); })""")
        assert changes == 0, f"{changes} glow updates while paused"
        # resume: it moves on from where it stopped
        s0 = s_of(glow())
        pg.evaluate("()=>window.__harness.setSession({title:'Sweep Song', artist:'The Testers', durationMs:200000, positionMs:12000, status:'playing'})")
        pg.wait_for_timeout(500)
        both = pg.evaluate("""() => { const a = document.querySelector('[data-testid=lyric-active] [data-testid=sung-line]');
            const g = document.querySelector('[data-testid=lyric-active] [data-testid=sung-glow]');
            return [a.style.getPropertyValue('--s'), g.style.getPropertyValue('--s')]; }""")
        assert float(both[1]) > s0, (both, s0)
        assert both[0] == both[1], both
        at(12000)
    check("the glow moves with playback only: speed setting ignored, frozen (no updates) when paused, moves on resume", glow_moves_with_playback_not_animation)

    def glow_on_wrapped_and_scrolled_lines():
        reply(LONGW)
        at(6200, title="Long Word Song", wait=600)
        r1, r2 = big().evaluate(GLYPH_RECTS), glow().evaluate(GLYPH_RECTS)
        assert len(r1) == len(r2) >= 2, (r1, r2)
        assert all(abs(p - q) < 0.6 for a, b in zip(r1, r2) for p, q in zip(a, b)), (r1, r2)
        pg.mouse.move(5, 450); pg.wait_for_timeout(1800)
        at(9000, title="Long Word Song")
        sg = pg.locator('[data-testid="compact-lyric"] [data-testid="sung-glow"]')
        t1 = small().evaluate("e => e.style.transform"); t2 = sg.evaluate("e => e.style.transform")
        assert t1 and t1 == t2, (t1, t2)
        a, b = small().evaluate(GLYPH_RECTS)[0], sg.evaluate(GLYPH_RECTS)[0]
        assert all(abs(p - q) < 0.6 for p, q in zip(a, b)), (a, b)
        box, layer = isl.bounding_box(), sg.evaluate("e => { const r = e.parentElement.getBoundingClientRect(); return {x:r.x, y:r.y, w:r.width, h:r.height}; }")
        assert layer["x"] >= box["x"] - 0.5 and layer["x"] + layer["w"] <= box["x"] + box["width"] + 0.5, (layer, box)
        assert layer["y"] >= box["y"] - 0.5 and layer["y"] + layer["h"] <= box["y"] + box["height"] + 0.5, (layer, box)
        reply(WORDY)
        isl.hover(); pg.wait_for_timeout(900); T("tab-lyrics").click(); pg.wait_for_timeout(300)
    check("the glow follows wrapped lines in the panel and the scrolling line in the pill, inside the island", glow_on_wrapped_and_scrolled_lines)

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
        assert any(e["note"] == "source=LRCLIB record=24154067 lines=30 word_lines=29 words=185 no_word_timing=no_words:1" for e in rows), rows
        sp.locator('[data-testid="timing-toggle"]').click(); sp.wait_for_timeout(300)
        sp.close()
        reply(WORDY)
    check("the developer timing log records which LRCLIB record was loaded and how much of it is word-timed", lyrics_row_in_timing_log)

    # ---------------------------------------------------------------- collapsed island
    def compact_fits():
        pg.mouse.move(5, 450); pg.wait_for_timeout(1800)
        at(12000)
        prev = None
        for _ in range(30):  # let any size transition finish before measuring
            box = isl.bounding_box()
            if box == prev:
                break
            prev = box; pg.wait_for_timeout(100)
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

"""Lyrics synchronisation and fitting (redesign stage 3). Run against `npm run dev` (test backend).

Timing checks measure when the DOM shows a new line relative to the lyric timestamp, with the player position
extrapolated exactly as on the real island."""
import json
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
LONG = "Counting down the miles we have left on this long and winding road that never seems to end, carrying every memory we ever made"
CJK = "夜空に輝く星たちが僕らの未来を照らしている、いつまでも変わらない約束のように"
RTL = "مرحبا بالعالم، هذه أغنية طويلة جدا عن الليل والنجوم والطريق الطويل"
EMOJI = "Last line after 👋🏽 café é and more words to make it long enough to scroll"
WORDS = "[00:15.00]<00:15.00>Counting <00:15.60>down <00:16.10>the <00:16.40>miles <00:17.00>we <00:17.30>have <00:17.70>left <00:18.20>on <00:18.40>this <00:18.70>long <00:19.40>road<00:20.00>\n"
LRC = ("[00:05.00]First line\n[00:10.00]Hold on\n" + WORDS + f"[00:25.00]{LONG}\n[00:30.00]{CJK}\n[00:35.00]{RTL}\n[00:40.00]{EMOJI}\n[00:45.00]End\n")
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 900, "height": 480})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
    pg.evaluate("()=>localStorage.removeItem('islet-test-settings')"); pg.reload(); pg.wait_for_selector('[data-testid="island"]')
    pg.mouse.move(5, 450)
    isl = pg.locator('[data-testid="island"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    sung = lambda scope='[data-testid="compact-lyric"]': pg.locator(f'{scope} [data-testid="sung-line"]')
    pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", LRC)

    def at(ms, status="paused", title="Night Drive", dur=200000):
        pg.evaluate("a=>window.__harness.setSession({title:a[2], artist:'The Testers', durationMs:a[3], positionMs:a[0], status:a[1]})", [ms, status, title, dur])
        pg.wait_for_timeout(350)

    def p_of(loc):
        v = loc.evaluate("e => e.style.getPropertyValue('--p')")
        return float(v.rstrip('%')) if v else None

    # ---------------------------------------------------------------- timing
    def line_change_at_timestamp():
        # Start playing 600 ms before "Hold on" (10.00 s) and time the moment the island shows it.
        at(9000); expect(sung()).to_have_text("First line")
        res = pg.evaluate("""() => new Promise((done) => {
          window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:9400, status:'playing'});
          const t0 = performance.now();
          const tick = () => { const e = document.querySelector('[data-testid=compact-lyric] [data-testid=sung-line]');
            if (e && e.textContent === 'Hold on') done(performance.now() - t0); else if (performance.now() - t0 > 3000) done(-1); else requestAnimationFrame(tick); };
          requestAnimationFrame(tick); })""")
        assert res > 0, "the next line never appeared"
        assert abs(res - 600) <= 60, f"line shown {res - 600:+.0f} ms from its timestamp"
        pg.wait_for_timeout(130)  # fully readable within the 120 ms fade, not after a staggered entrance
        op = sung().evaluate("e => parseFloat(getComputedStyle(e).opacity)")
        assert op == 1, f"opacity {op} 130 ms after the line started"
    check("a new line appears at its timestamp (within one or two frames)", line_change_at_timestamp)

    def speed_is_cosmetic():
        for speed in (0.25, 3):
            pg.evaluate("s=>window.__harness.patchSettings({music:{lyricsAnimationSpeed:s}})", speed); pg.wait_for_timeout(200)
            at(9000)
            res = pg.evaluate("""() => new Promise((done) => {
              window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:9500, status:'playing'});
              const t0 = performance.now();
              const tick = () => { const e = document.querySelector('[data-testid=compact-lyric] [data-testid=sung-line]');
                if (e && e.textContent === 'Hold on') done(performance.now() - t0); else if (performance.now() - t0 > 3000) done(-1); else requestAnimationFrame(tick); };
              requestAnimationFrame(tick); })""")
            assert abs(res - 500) <= 60, f"speed {speed}: line shown {res - 500:+.0f} ms from its timestamp"
            dur = sung().evaluate("e => parseFloat(getComputedStyle(e).animationDuration) * 1000")
            assert 59 <= dur <= 241, f"speed {speed}: fade {dur} ms"
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsAnimationSpeed:1}})")
    check("the animation-speed setting changes only the fade, never when a line appears", speed_is_cosmetic)

    def pause_freezes_and_seek_is_immediate():
        at(16500)  # inside the word-timed line
        p0 = p_of(sung()); pg.wait_for_timeout(800); assert p_of(sung()) == p0, "the sweep moved while paused"
        start = pg.evaluate("""() => new Promise((done) => {
          window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:35200, status:'paused'});
          const t0 = performance.now();
          const tick = () => { const e = document.querySelector('[data-testid=compact-lyric] [data-testid=sung-line]');
            if (e && e.getAttribute('dir') && e.textContent.startsWith('مرحبا')) done(performance.now() - t0); else if (performance.now() - t0 > 2000) done(-1); else requestAnimationFrame(tick); };
          requestAnimationFrame(tick); })""")
        assert 0 <= start <= 50, f"seek took {start:.0f} ms to show the line"
    check("pause freezes the sweep; a seek shows the right line on the next frame", pause_freezes_and_seek_is_immediate)

    def track_change_resets():
        at(26000); expect(sung()).to_contain_text("Counting down")
        pg.evaluate("()=>window.__harness.setLyricsReply(null)")
        at(1000, title="Another Song")
        expect(T("view-media")).to_be_visible(timeout=3000)
        assert T("compact-lyric").count() == 0, "old lyrics stayed after the track changed"
        pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", LRC)
    check("a track change drops the previous track's lyrics", track_change_resets)

    # ---------------------------------------------------------------- line vs word timing
    def line_level_is_whole_line():
        at(10500)
        assert sung().get_attribute("data-mode") == "line"
        assert p_of(sung()) is None, "line-level lyrics were given a sweep position"
        assert not sung().evaluate("e => getComputedStyle(e).color").endswith(", 0)")
    check("line-level lyrics: the whole line is lit, no sweep is invented", line_level_is_whole_line)

    def word_level_sweeps():
        vals = []
        for ms in (15000, 16000, 17500, 19000, 20000):
            at(ms); assert sung().get_attribute("data-mode") == "sweep"; vals.append(p_of(sung()))
        assert vals[0] == 0 and all(a < b for a, b in zip(vals, vals[1:-1])) and vals[-1] == 100, vals
        assert sung().evaluate("e => e.children.length") == 0
    check("word-timed lyrics: the sweep follows the word stamps (0% -> 100%), one text run", word_level_sweeps)

    # ---------------------------------------------------------------- fitting: collapsed
    def compact_fits(ms, label):
        at(ms)
        box = isl.bounding_box(); cl = T("compact-lyric").bounding_box()
        assert round(box["height"]) == 38 and round(box["width"]) == 400, box
        assert cl["x"] >= box["x"] - 0.5 and cl["x"] + cl["width"] <= box["x"] + box["width"] + 0.5, (label, cl, box)
        assert cl["height"] <= 21, (label, "more than one line", cl)
        assert pg.evaluate("document.querySelector('[data-testid=island]').scrollLeft") == 0

    for label, ms in (("short", 10500), ("long", 26000), ("CJK", 31000), ("RTL", 36000), ("emoji and combining marks", 41000)):
        check(f"collapsed: {label} line stays one line inside the 400 x 38 pill", lambda ms=ms, label=label: compact_fits(ms, label))

    def long_line_reveals():
        xs = []
        for ms in (25300, 27500, 29700):
            at(ms)
            xs.append(sung().evaluate("e => new DOMMatrix(getComputedStyle(e).transform).m41"))
        assert xs[0] == 0 and xs[2] < xs[1] < 0, xs
        vp = pg.locator('[data-testid="compact-lyric"] .sung-follow')
        assert vp.get_attribute("data-fade-start") == "true" and vp.get_attribute("data-fade-end") == "false"
        at(25300)
        assert vp.get_attribute("data-fade-start") == "false" and vp.get_attribute("data-fade-end") == "true"
    check("collapsed: a long line holds, then scrolls to its end before the next line, with fades only where text is hidden", long_line_reveals)

    def short_line_never_scrolls():
        at(10500)
        assert sung().evaluate("e => getComputedStyle(e).transform") == "none"
        vp = pg.locator('[data-testid="compact-lyric"] .sung-follow')
        assert vp.get_attribute("data-fade-start") == "false" and vp.get_attribute("data-fade-end") == "false"
    check("collapsed: a line that fits is centred, never scrolled or faded", short_line_never_scrolls)

    def idle_frames_for_short_line():
        pg.evaluate("()=>{window.__raf=0;const r=window.requestAnimationFrame.bind(window);window.requestAnimationFrame=(cb)=>{window.__raf++;return r(cb)}}")
        at(5200, status="playing"); pg.wait_for_timeout(300)
        # the active-line check needs frames while playing; the line itself must not add a second subscriber
        n = pg.evaluate("window.__raf"); pg.wait_for_timeout(1000); per_s = pg.evaluate("window.__raf") - n
        assert per_s < 75, f"{per_s} frames per second"
        at(5200)
    check("playing a short line-level line costs one shared frame loop, nothing more", idle_frames_for_short_line)

    # ---------------------------------------------------------------- fitting: expanded
    def expand(tab):
        isl.hover(); pg.wait_for_timeout(900)
        if isl.get_attribute("data-expanded") != "true":
            pg.evaluate("window.__harness.emitIslandToggle()"); pg.wait_for_timeout(900)
        T(f"tab-{tab}").click(); pg.wait_for_timeout(500)

    def expanded_fits(tab, scope):
        expand(tab)
        for ms in (10500, 19000, 26000, 31000, 36000, 41000):
            at(ms)
            box = isl.bounding_box()
            assert [round(box["width"]), round(box["height"])] == [540, 300], ("island resized", box)
            el = pg.locator(scope)
            r = el.bounding_box()
            pad = el.evaluate("e => parseFloat(getComputedStyle(e).paddingTop) + parseFloat(getComputedStyle(e).paddingBottom)")
            r = {**r, "height": r["height"] - pad}
            fs = el.evaluate("e => parseFloat(getComputedStyle(e).fontSize)")
            lh = el.evaluate("e => parseFloat(getComputedStyle(e).lineHeight) || parseFloat(getComputedStyle(e).fontSize) * 1.3")
            assert r["height"] <= 2 * lh + 2, (tab, ms, "more than two lines", r, lh)
            assert r["x"] >= box["x"] and r["x"] + r["width"] <= box["x"] + box["width"], (tab, ms, "outside the island", r, box)
            assert el.evaluate("e => e.scrollWidth <= e.clientWidth + 1"), (tab, ms, "horizontal overflow")
            assert fs >= 11, fs

    check("music tab: the current line is at most two lines and the island never resizes", lambda: expanded_fits("music", '[data-testid="peek-now"]'))
    check("lyrics tab: the active line is at most two lines and the island never resizes", lambda: expanded_fits("lyrics", '[data-testid="lyric-active"]'))

    def rtl_direction():
        at(36000)
        el = pg.locator('[data-testid="lyric-active"] [data-testid="sung-line"]')
        assert el.get_attribute("dir") == "auto" and el.get_attribute("data-rtl") == "true"
        assert el.evaluate("e => getComputedStyle(e).direction") == "rtl"
    check("right-to-left lines are laid out right to left", rtl_direction)

    # ---------------------------------------------------------------- matching
    def waits_for_duration():
        pg.mouse.move(5, 450); pg.keyboard.press("Escape"); pg.wait_for_timeout(500)
        before = len(pg.evaluate("window.__harness.lyricsCalls"))
        pg.evaluate("()=>window.__harness.setSession({title:'No Length Yet', artist:'Band', durationMs:null, positionMs:1000, status:'paused'})")
        pg.wait_for_timeout(700)
        assert len(pg.evaluate("window.__harness.lyricsCalls")) == before, "looked up before the player reported a length"
        pg.evaluate("()=>window.__harness.setSession({title:'No Length Yet', artist:'Band', durationMs:180000, positionMs:1000, status:'paused'})")
        pg.wait_for_timeout(500)
        calls = pg.evaluate("window.__harness.lyricsCalls")[before:]
        assert calls and calls[-1]["durationMs"] == 180000, calls
    check("an online lookup waits briefly for the track length instead of guessing the recording", waits_for_duration)

    def relooks_when_duration_arrives():
        before = len(pg.evaluate("window.__harness.lyricsCalls"))
        pg.evaluate("()=>window.__harness.setSession({title:'Late Length', artist:'Band', durationMs:null, positionMs:1000, status:'paused'})")
        pg.wait_for_timeout(1900)  # longer than the wait: a lookup without the length happens
        first = pg.evaluate("window.__harness.lyricsCalls")[before:]
        assert len(first) == 1 and first[0]["durationMs"] is None, first
        pg.evaluate("()=>window.__harness.setSession({title:'Late Length', artist:'Band', durationMs:200000, positionMs:1500, status:'paused'})")
        pg.wait_for_timeout(500)
        calls = pg.evaluate("window.__harness.lyricsCalls")[before:]
        assert len(calls) == 2 and calls[1]["durationMs"] == 200000, calls
    check("when the length arrives after a lookup, lyrics are looked up again for the right recording", relooks_when_duration_arrives)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)

    # ---------------------------------------------------------------- developer timing log
    def timing_log():
        sp = ctx.new_page(); sp.goto(BASE + "/settings.html"); sp.wait_for_selector('[data-testid="settings"]')
        sp.locator('[data-testid="page-developer"]').click(); sp.wait_for_timeout(300)
        assert sp.locator('[data-testid="timing-heard"]').count() == 0
        sp.locator('[data-testid="timing-toggle"]').click(); sp.wait_for_timeout(300)
        expect(sp.locator('[data-testid="timing-path"]')).to_contain_text("media-timing-")
        pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", LRC)
        at(5500); at(10500)
        sp.locator('[data-testid="timing-heard"]').click(); sp.wait_for_timeout(200)
        expect(sp.locator('[data-testid="timing-marks"]')).to_have_text("1 line marked")
        at(15500)  # the word-timed line
        events = pg.evaluate("window.__harness.timingEvents")
        lines = [e for e in events if e["kind"] == "line"]
        assert any("index=1 line_ms=10000" in e["note"] and "words=0" in e["note"] for e in lines), events
        assert any("index=2 line_ms=15000" in e["note"] and "words=1 first_word_ms=15000 words_end_ms=20000" in e["note"] for e in lines), lines
        assert all("Hold on" not in e["note"] and "First" not in e["note"] for e in events), "lyric text was logged"
        assert any(e["kind"] == "heard" for e in events), events
        sp.locator('[data-testid="timing-toggle"]').click(); sp.wait_for_timeout(300)
        expect(sp.locator('[data-testid="timing-path"]')).to_contain_text("Saved")
        n = len(pg.evaluate("window.__harness.timingEvents")); at(15500)
        assert len(pg.evaluate("window.__harness.timingEvents")) == n, "lines were logged after the log was turned off"
        sp.close()
    check("timing log: off by default; when on, the island logs each line (index and stamp only) and Line started adds a mark", timing_log)

    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

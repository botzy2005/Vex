"""Karaoke glow consistency on genuinely word-synchronised songs. Run against `npm run dev` (test backend).

The lyrics are real LRCLIB records as VEX's backend emits them (crates/vex-core merges syncedLyrics and the word-timed
Lyricsfile; the Rust tests assert these files byte for byte). Lyric letters are masked to x; every timestamp is real.

* 34325089 (The One That Got Away): its two lists disagree by up to a second. On the laptop (12 Dec log) only 29 of 55
  lines swept and glowed: the UI discarded the word timing of the 26 lines whose words start 510-1000 ms before their
  synced stamp. It has very short words ("X"), long ones, 50 ms gaps, long lines that wrap or scroll.
* 24154067 (Loser): 29 word-timed lines and one line without word timing.

Each check reads the glow two ways: the `glow` rows the island writes to the developer timing log (what VEX itself
concludes about the glow it rendered, and why it is absent), and the screen pixels (the light the glow layer adds at the
sweep boundary, measured by hiding that layer), so a diagnostic cannot vouch for itself.
"""
import base64
import io
import re
import sys
from pathlib import Path
from PIL import Image, ImageChops
from playwright.sync_api import sync_playwright

BASE = "http://localhost:1420"
FIX = Path(__file__).parent / "fixtures"
ONE = (FIX / "lrclib-34325089-merged.lrc").read_text(encoding="utf-8")
LOSER = (FIX / "lrclib-24154067-merged.lrc").read_text(encoding="utf-8")
PLAIN = "[00:01.00]Only line timing here\n[00:06.00]Second plain line\n"
SURFACES = {  # surface -> (tab to open or None for the collapsed pill, element holding the line, element to screenshot)
    "pill": (None, "[data-testid=compact-lyric]", "[data-testid=compact-lyric]"),
    "music": ("music", "[data-testid=peek-now]", "[data-testid=lyric-peek]"),
    "lyrics": ("lyrics", "[data-testid=lyric-active]", "[data-testid=lyrics-view]"),
}
PRESETS = {  # the six presets in src/settings/presets.ts
    "midnight": ("dark", "artwork", "#a5b4fc"), "graphite": ("dark", "custom", "#c3c8d4"), "aurora": ("dark", "custom", "#5eead4"),
    "ember": ("dark", "custom", "#fb923c"), "notch": ("dark", "artwork", "#a5b4fc"), "daylight": ("light", "custom", "#5b6cd6"),
}


def ms(s):
    m, rest = s.split(":")
    return int(m) * 60000 + round(float(rest) * 1000)


def word_lines(lrc):
    """(line stamp, word stamps, words end, next line stamp) for every word-tagged line."""
    st = [l for l in lrc.splitlines() if l.startswith("[")]
    out = []
    for i, l in enumerate(st):
        if "<" not in l:
            continue
        tags = [ms(t) for t in re.findall(r"<(\d+:\d+\.\d+)>", l)]
        nxt = ms(st[i + 1][1:st[i + 1].index("]")]) if i + 1 < len(st) else tags[-1] + 3000
        out.append((ms(l[1:l.index("]")]), tags[:-1], tags[-1], nxt))
    return out


ONE_LINES = word_lines(ONE)
LOSER_LINES = word_lines(LOSER)
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:900])


def cover(rgb):
    im = Image.new("RGB", (64, 64), rgb)
    buf = io.BytesIO(); im.save(buf, "PNG")
    return "data:image/png;base64," + base64.b64encode(buf.getvalue()).decode()


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 900, "height": 480})
    pg = ctx.new_page()
    pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
    sp = ctx.new_page(); sp.goto(BASE + "/settings.html"); sp.wait_for_timeout(600)
    sp.locator('[data-testid="page-developer"]').click(); sp.wait_for_timeout(300)
    sp.locator('[data-testid="timing-toggle"]').click(); sp.wait_for_timeout(400)
    pg.bring_to_front()
    surface_now = {"name": "pill"}

    def look(theme="dark", source="custom", accent="#a5b4fc"):
        pg.evaluate("a=>window.__harness.patchSettings({appearance:a})", {"theme": theme, "accentSource": source, "customAccent": accent})

    # The harness replaces the whole session on every call, so the page keeps the last one and changes only what is given.
    pg.evaluate("()=>{window.__put=(p)=>{window.__sess={...(window.__sess||{}),...p,positionUpdatedAt:Date.now()}; window.__harness.setSession(window.__sess);};"
                "window.__now=()=>{const s=window.__sess; return s.status==='playing' ? s.positionMs + (Date.now()-s.positionUpdatedAt)*(s.playbackRate||1) : s.positionMs;};}")

    def put(**kw):
        pg.evaluate("p=>window.__put(p)", kw)

    def load(lrc, record, art=None):
        pg.evaluate("([l,r])=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB', recordId:r})", [lrc, record])
        pg.evaluate("s=>{window.__sess=s; window.__put({});}", {"title": f"Record {record}", "artist": "LRCLIB", "durationMs": 240000, "positionMs": 1000,
                                                             "status": "paused", "playbackRate": 1, **({"artworkUrl": art} if art else {})})
        pg.wait_for_timeout(400)

    def at(t):
        put(positionMs=t, status="paused")

    def show(surface):
        tab = SURFACES[surface][0]
        if tab is None:
            pg.mouse.move(5, 470); pg.wait_for_timeout(1300)
        else:
            if pg.locator('[data-testid=tab-music]').count() == 0:
                pg.locator('[data-testid=island]').hover(); pg.wait_for_timeout(900)
            pg.locator(f'[data-testid=tab-{tab}]').click(); pg.wait_for_timeout(700)
        surface_now["name"] = surface

    def events(since=0, kind="glow"):
        return [e for e in pg.evaluate("window.__harness.timingEvents")[since:] if e["kind"] == kind]

    def n_events():
        return len(pg.evaluate("window.__harness.timingEvents"))

    def kv(note):
        return dict(re.findall(r"(\w+)=(\S+)", note))

    def light(surface=None):
        """Brightest change (0-255) the glow layer makes within 1.2 em of the sweep boundary, and the boundary's x."""
        surface = surface or surface_now["name"]
        _, line_sel, shot_sel = SURFACES[surface]
        box = pg.locator(shot_sel)
        info = pg.evaluate("""([ls, ss]) => { const host = document.querySelector(ls); const l = host && host.querySelector('[data-testid=sung-line]');
            const g = host && host.querySelector('[data-testid=sung-glow]'); const box = document.querySelector(ss).getBoundingClientRect();
            if (!l || !g) return null; const s = parseFloat(g.style.getPropertyValue('--s') || '0');
            const rs = [...l.getClientRects()].filter(r => r.width > 0); const total = rs.reduce((a, r) => a + r.width, 0); let left = s * total, pt = null;
            for (const r of rs) { if (left <= r.width || r === rs[rs.length - 1]) { pt = [r.left + Math.min(left, r.width), r.top + r.height / 2]; break; } left -= r.width; }
            const em = parseFloat(getComputedStyle(l).fontSize); return {x: pt[0] - box.left, y: pt[1] - box.top, em, s}; }""", [line_sel, shot_sel])
        if not info:
            return 0, None
        on = Image.open(io.BytesIO(box.screenshot())).convert("RGB")
        pg.evaluate("()=>document.querySelectorAll('.sung-glow-layer').forEach(e=>e.style.visibility='hidden')")
        off = Image.open(io.BytesIO(box.screenshot())).convert("RGB")
        pg.evaluate("()=>document.querySelectorAll('.sung-glow-layer').forEach(e=>e.style.visibility='')")
        d = ImageChops.difference(on, off).convert("L")
        r = 1.2 * info["em"]
        crop = d.crop((max(0, int(info["x"] - r)), max(0, int(info["y"] - r)), min(d.width, int(info["x"] + r)), min(d.height, int(info["y"] + r))))
        return (crop.getextrema()[1] if crop.width and crop.height else 0), info

    def core_colour(surface=None):
        """The brightest pixels the glow adds near the boundary (RGB), on the glow-on screenshot."""
        surface = surface or surface_now["name"]
        box = pg.locator(SURFACES[surface][2])
        on = Image.open(io.BytesIO(box.screenshot())).convert("RGB")
        pg.evaluate("()=>document.querySelectorAll('.sung-glow-layer').forEach(e=>e.style.visibility='hidden')")
        off = Image.open(io.BytesIO(box.screenshot())).convert("RGB")
        pg.evaluate("()=>document.querySelectorAll('.sung-glow-layer').forEach(e=>e.style.visibility='')")
        a, o = on.load(), off.load()
        lum = lambda q: 0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2]
        px = sorted(((lum(a[x, y]) - lum(o[x, y]), a[x, y]) for x in range(on.width) for y in range(on.height)), reverse=True)[:30]
        return [q for _, q in px]

    def unexpected(rows):
        ok = ("ok", "paused", "before_first_word", "line_sung", "fading_in", "scrolling_into_view")
        return [r["note"] for r in rows if kv(r["note"]).get("state") == "absent" and kv(r["note"]).get("reason", "").split(":")[0] not in ok]

    look()
    load(ONE, 34325089)

    # ---- 1. the renderer receives the real word timing
    def every_line_reaches_the_renderer():
        rows = events(kind="lyrics")
        assert rows and "record=34325089 lines=55 word_lines=55 words=323" in rows[-1]["note"], rows
        assert "no_word_timing=" not in rows[-1]["note"], rows[-1]
        n = n_events(); load(LOSER, 24154067)
        row = events(n, "lyrics")[-1]["note"]
        assert "record=24154067 lines=30 word_lines=29 words=185 no_word_timing=no_words:1" in row, row
        load(ONE, 34325089)
    check("timing log: all 55 lines of the real record reach the renderer word-timed (Loser: 29 of 30, the other has no words)", every_line_reaches_the_renderer)

    # ---- 2. dense stepping through every word-timed line, on every surface: the glow never drops out while words are sung
    def sweep_every_line(surface, pixel_every):
        def run():
            show(surface)
            bad, dark, lines_seen = [], [], 0
            for k, (stamp, words, wend, nxt) in enumerate(ONE_LINES):
                start, stop = max(stamp, words[0]) + 40, min(wend, nxt) - 40
                if stop <= start:
                    continue
                n = n_events()
                t = start
                while t < stop:
                    at(t); pg.wait_for_timeout(12); t += 140
                at(stop); pg.wait_for_timeout(20)
                rows = events(n)
                bad += unexpected(rows)
                states = {kv(r["note"]).get("state") for r in rows if kv(r["note"]).get("line_ms") == str(stamp)}
                if "frozen" not in states and "visible" not in states:
                    bad.append(f"line {stamp}: never visible ({[r['note'] for r in rows][-3:]})")
                lines_seen += 1
                if k % pixel_every == 0:
                    at(start + (stop - start) * 0.5); pg.wait_for_timeout(40)
                    lit, info = light(surface)
                    if lit < 40:
                        dark.append((stamp, lit, info and round(info["s"], 3)))
            assert lines_seen >= 50, lines_seen
            assert not bad, bad[:8]
            assert not dark, f"no glow light at the boundary: {dark[:8]}"
        return run
    check("Music panel: every word-timed line glows from its first word to its last (dense steps + pixels on every line)", sweep_every_line("music", 1))
    check("Lyrics tab: every word-timed line glows from its first word to its last (dense steps + pixels on every 3rd line)", sweep_every_line("lyrics", 3))
    check("collapsed pill: every word-timed line glows, long lines scrolling with it (dense steps + pixels on every 3rd line)", sweep_every_line("pill", 3))

    # ---- 3. the 26 lines whose words start before their synced stamp glow the moment they become active
    def early_lines_glow_on_activation():
        show("music")
        early = [(stamp, words) for stamp, words, _, _ in ONE_LINES if stamp - words[0] > 500]
        assert len(early) == 26, len(early)
        dark = []
        for stamp, words in early:
            at(stamp + 30); pg.wait_for_timeout(50)
            lit, info = light()
            if lit < 40 or info["s"] <= 0:
                dark.append((stamp, lit, info and info["s"]))
        assert not dark, dark[:6]
    check("the 26 lines whose real word stamps start up to 1 s before the synced stamp glow as soon as they are shown", early_lines_glow_on_activation)

    # ---- 4. very short words, a 50 ms gap, a long word
    def short_and_long_words():
        # every pair of words in both records that start within 120 ms of each other (very short words, tiny gaps: 70,
        # 80, 100, 119 and 120 ms), away from the line's start so the glow's rise is not what is measured
        found = 0
        for lrc, rec, lines in ((LOSER, 24154067, LOSER_LINES), (ONE, 34325089, ONE_LINES)):
            load(lrc, rec); show("music")
            pairs = [(w1, w2) for stamp, words, _, _ in lines for w1, w2 in zip(words, words[1:])
                     if w2 - w1 <= 120 and w1 >= max(stamp, words[0]) + 240]
            found += len(pairs)
            for w1, w2 in pairs:
                seen = []
                for t in (w1 + 3, (w1 + w2) // 2, w2 + 3, w2 + 40):
                    at(t); pg.wait_for_timeout(35)
                    lit, info = light()
                    assert lit >= 40, ("dark between tightly timed words", rec, w1, w2, t, lit)
                    seen.append(info["x"])
                assert all(b2 >= a2 - 0.5 for a2, b2 in zip(seen, seen[1:])), f"the boundary went backwards: {seen}"
        assert found >= 5, found
        long = next(l for l in ONE_LINES if l[1][0] == 68880)  # 'Xxxxxxxxx ' sung from 68880 to 69490
        xs = []
        for t in range(69000, 69490, 80):
            at(t); pg.wait_for_timeout(40)
            lit, info = light()
            assert lit >= 40, (t, lit)
            xs.append(info["x"])
        assert all(b2 > a2 for a2, b2 in zip(xs, xs[1:])), f"the glow did not travel across the long word: {xs}"
    check("very short words and 70-120 ms gaps between words (both records), and a long word: the glow stays lit and moves forward", short_and_long_words)

    # ---- 5. line transitions
    def transitions():
        dark, dim, straight_on = [], [], 0
        for lrc, rec, lines in ((LOSER, 24154067, LOSER_LINES), (ONE, 34325089, ONE_LINES)):
            load(lrc, rec); show("music")
            for (s1, w1, e1, n1), (s2, w2, e2, n2) in zip(lines, lines[1:]):
                if n1 != s2:
                    continue  # a break line in between
                end1 = min(e1, n1)
                # singing runs straight on when the next line's first word comes within 150 ms of this line's end: then
                # the glow must not dip at all; otherwise it rises from silence over 120 ms, so look after that
                on = w2[0] - end1 <= 150
                straight_on += on
                first2 = max(s2, w2[0])
                if on:
                    # strength right at the change: no dip (rising from zero it would be ~0.13 here)
                    at(first2 + 15); pg.wait_for_timeout(35)
                    g = pg.evaluate("()=>parseFloat(document.querySelector('[data-testid=peek-now] [data-testid=sung-glow]').style.getPropertyValue('--g'))")
                    if g < 0.7:
                        dim.append((rec, s2, round(g, 3)))
                # light once the first word is under way (at its very first instant almost nothing is sung to glow)
                into = max(150, (w2[1] - w2[0]) * 0.3 if len(w2) > 1 else 150)
                for t in (s2 - 60, first2 + into):
                    at(t); pg.wait_for_timeout(35)
                    words, wend = (w1, end1) if t < s2 else (w2, min(e2, n2))
                    if not (words[0] <= t <= wend):
                        continue
                    lit, _ = light()
                    if lit < 40:
                        dark.append((rec, s2, t, lit))
        assert straight_on >= 12, straight_on
        assert not dim, f"the glow strength dipped at a line change where the singing runs straight on: {dim[:8]}"
        assert not dark, f"the glow dropped out around a line change: {dark[:8]}"
    check("line changes: the glow is lit across every change, with no dip where the singing runs straight on", transitions)

    # ---- 6. pause, resume and seek in real time
    def pause_resume_seek():
        show("music")
        line = ONE_LINES[20]
        t0 = line[1][0] + 200
        put(positionMs=t0, status="playing")
        pg.wait_for_timeout(700)
        s_play = pg.evaluate("()=>parseFloat(document.querySelector('[data-testid=peek-now] [data-testid=sung-glow]').style.getPropertyValue('--s'))")
        # pause where the player is now
        n = n_events()
        pg.evaluate("()=>window.__put({positionMs: window.__now(), status:'paused'})")
        pg.wait_for_timeout(150)
        lit1, i1 = light(); pg.wait_for_timeout(600); lit2, i2 = light()
        assert lit1 >= 40 and abs(i1["x"] - i2["x"]) < 0.5 and i1["s"] == i2["s"], (lit1, i1, i2)
        assert i1["s"] >= s_play, (s_play, i1)
        rows = events(n)
        assert any(kv(r["note"]).get("state") == "frozen" and kv(r["note"]).get("reason") == "paused" for r in rows), [r["note"] for r in rows]
        # resume from the same spot: the boundary continues forward
        n = n_events()
        put(status="playing")
        pg.wait_for_timeout(500)
        s_after = pg.evaluate("()=>parseFloat(document.querySelector('[data-testid=peek-now] [data-testid=sung-glow]').style.getPropertyValue('--s'))")
        assert s_after > i2["s"], (i2["s"], s_after)
        assert any(kv(r["note"]).get("state") == "visible" for r in events(n)), "no visible row after resuming"
        # seek far ahead: the glow is at the new boundary in the very next paint
        target = ONE_LINES[40]
        mid = target[1][0] + (target[2] - target[1][0]) // 2
        put(positionMs=mid, status="paused")
        pg.wait_for_timeout(30)
        lit, info = light()
        assert lit >= 40 and 0.05 < info["s"] < 0.98, (lit, info)
        assert pg.evaluate("()=>document.querySelector('[data-testid=peek-now] [data-testid=sung-line]').textContent.length") > 0
    check("pause freezes the glow (frozen/paused row), resume continues it, a seek repositions it at once", pause_resume_seek)

    # ---- 7. album-art colours (Music panel with the cover backdrop)
    def album_art():
        for name, rgb in (("orange", (232, 110, 40)), ("blue", (40, 110, 230)), ("white", (238, 238, 230)), ("black", (8, 8, 10))):
            look("dark", "artwork", "#a5b4fc")
            load(ONE, 34325089, art=cover(rgb))
            show("music")
            n = n_events()
            at(ONE_LINES[10][1][0] + 600); pg.wait_for_timeout(500)
            lit, info = light()
            assert lit >= 40, (name, lit)
            core = core_colour()
            chroma = max(max(q) - min(q) for q in core[:10])
            assert chroma < 45, (name, core[:4])
            bad = [r["note"] for r in events(n) if "low_contrast" in r["note"] or kv(r["note"]).get("state") == "absent" and "fading_in" not in r["note"] and "before_first_word" not in r["note"]]
            assert not bad, (name, bad)
        load(ONE, 34325089)
    check("album-art accents (orange, blue, white, black covers): the glow stays a bright near-white bloom, never low contrast", album_art)

    # ---- 8. all six presets, Music panel and Lyrics tab
    def presets():
        for name, (theme, source, accent) in PRESETS.items():
            look(theme, source, accent)
            for surface in ("music", "lyrics"):
                show(surface)
                n = n_events()
                at(max(ONE_LINES[12][0], ONE_LINES[12][1][0]) + 500); pg.wait_for_timeout(250)
                lit, info = light()
                need = 25 if theme == "light" else 40
                assert lit >= need, (name, surface, lit)
                bad = unexpected(events(n))
                assert not bad, (name, surface, bad)
        look()
    check("all six presets (Midnight, Graphite, Aurora, Ember, Notch, Daylight), Music panel and Lyrics tab: the glow is lit", presets)

    # ---- 9. why the glow is absent, when it is
    def reasons():
        n = n_events()
        load(LOSER, 24154067); show("music")
        last = word_lines(LOSER)
        plain_stamp = 208890  # the one line without word timing in this record
        at(plain_stamp + 500); pg.wait_for_timeout(150)
        rows = events(n)
        assert any(f"line_ms={plain_stamp}" in r["note"] and "reason=no_word_timing" in r["note"] for r in rows), [r["note"] for r in rows][-4:]
        n = n_events()
        pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", PLAIN)
        put(title="Plain", positionMs=2000, status="paused"); pg.wait_for_timeout(500)
        assert pg.locator('[data-testid=sung-glow]').count() == 0, "line-level lyrics got a glow"
        assert any("reason=line_level" in r["note"] for r in events(n)), [r["note"] for r in events(n)]
        n = n_events()
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsStyle:'line', karaoke:false}})"); load(ONE, 34325089); at(ONE_LINES[5][1][0] + 300); pg.wait_for_timeout(200)
        assert any("reason=sweep_off" in r["note"] for r in events(n)), [r["note"] for r in events(n)]
        pg.evaluate("()=>window.__harness.patchSettings({music:{lyricsStyle:'letters'}})"); pg.wait_for_timeout(200)
        # an element on top of the boundary is named
        show("music"); at(ONE_LINES[5][1][0] + 300); pg.wait_for_timeout(200)
        n = n_events()
        pg.evaluate("""()=>{const l=document.querySelector('[data-testid=peek-now]').getBoundingClientRect(); const d=document.createElement('div'); d.id='blocker';
            d.style.cssText=`position:fixed;left:${l.left}px;top:${l.top}px;width:${l.width}px;height:${l.height}px;z-index:99;background:rgba(0,0,0,0.01)`; document.body.appendChild(d);}""")
        at(ONE_LINES[5][1][0] + 700); pg.wait_for_timeout(150)
        assert any("reason=covered:" in r["note"] for r in events(n)), [r["note"] for r in events(n)]
        pg.evaluate("()=>document.getElementById('blocker').remove()")
        # the island slid away
        n = n_events()
        pg.evaluate("()=>window.__harness.patchSettings({island:{visibility:'auto',autoHideDelayMs:300}})"); pg.mouse.move(5, 470); pg.wait_for_timeout(1500)
        assert pg.locator(".stage").get_attribute("data-hide-phase") == "hidden"
        assert any("reason=island_hidden" in r["note"] for r in events(n)), [r["note"] for r in events(n)]
        pg.evaluate("()=>window.__harness.patchSettings({island:{visibility:'always'}})"); pg.wait_for_timeout(600)
        assert all("Xxx" not in e["note"] and "xxx" not in e["note"] for e in pg.evaluate("window.__harness.timingEvents")), "lyric text was logged"
    check("the log names why a glow is absent: no_word_timing, line_level, sweep_off, covered, island_hidden (never lyric text)", reasons)

    b.close()

print(f"{sum(results)}/{len(results)} glow consistency checks passed")
sys.exit(0 if all(results) else 1)

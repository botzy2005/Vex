"""Expanded island panels (redesign stage 4): one header per panel, shared empty states, no disabled no-op actions,
everything inside the fixed 540 x 300 island, and a progress bar that only writes when it visibly changes.
Run against `npm run dev` (test backend)."""
import json
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
SVG = ("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='300' height='300'>"
       "<rect width='300' height='300' fill='%23d86aa5'/></svg>")
PANELS = {  # tab -> panel test id
    "assistant": "assistant-panel", "notifications": "notifications-panel", "clipboard": "clipboard-panel",
    "screenshot": "screenshot-panel", "widgets": "widgets-tab", "transfers": None,
}
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


def seed(settings):
    return f"try{{if(!sessionStorage.getItem('seeded')){{localStorage.setItem('islet-test-settings', {json.dumps(json.dumps(settings))});sessionStorage.setItem('seeded','1')}}}}catch(e){{}}"


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 900, "height": 520})
    ctx.add_init_script(seed({"notifications": {"enabled": True}, "clipboard": {"enabled": True}, "connect": {"enabled": True}}))
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
    isl = pg.locator('[data-testid="island"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')

    def expand():
        isl.hover(); pg.wait_for_timeout(900)
        if isl.get_attribute("data-expanded") != "true":
            pg.evaluate("window.__harness.emitIslandToggle()"); pg.wait_for_timeout(900)

    def tab(t):
        T(f"tab-{t}").click(); bb = isl.bounding_box(); pg.mouse.move(bb["x"] + bb["width"] / 2, bb["y"] + bb["height"] - 6); pg.wait_for_timeout(450)

    def body():
        return pg.locator('[data-testid="view-expanded"] .body')

    def inside(sel_root):
        return pg.evaluate("""(sel) => { const i = document.querySelector('[data-testid=island]').getBoundingClientRect();
          const root = document.querySelector(sel); const out = [];
          for (const el of root.querySelectorAll('*')) { const r = el.getBoundingClientRect(); if (!r.width || !r.height) continue;
            if (getComputedStyle(el).visibility === 'hidden') continue;
            if (el.closest('.notif-list, .clip-list, .shot-list, .chat-scroll, .itx, .wt, .lyr-viewport')) {
              // scrolling lists may run past their viewport, which clips them; their viewport must still be inside
              continue; }
            if (r.left < i.left - 0.5 || r.right > i.right + 0.5 || r.top < i.top - 0.5 || r.bottom > i.bottom + 0.5) out.push(String(el.className).slice(0, 40)); }
          return out; }""", sel_root)

    def headers_in_empty_states():
        expand()
        for t, pid in PANELS.items():
            tab(t)
            heads = body().locator(".panel-head")
            assert heads.count() == 1, f"{t}: {heads.count()} panel headers"
            title = heads.locator(".panel-title").inner_text().strip()
            assert title, f"{t}: empty title"
            disabled = heads.locator("button:disabled").count()
            assert disabled == 0, f"{t}: {disabled} disabled header actions (should be hidden)"
            assert inside('[data-testid="view-expanded"]') == [], f"{t}: content outside the island"
            assert [round(isl.bounding_box()["width"]), round(isl.bounding_box()["height"])] == [540, 300]
    check("every panel has one titled header, no disabled no-op actions, and fits the fixed island", headers_in_empty_states)

    def shared_empty_states():
        for t, empty in (("notifications", "notif-empty"), ("clipboard", "clip-empty"), ("screenshot", "shot-empty"),
                         ("widgets", "widgets-empty"), ("transfers", "itx-empty")):
            tab(t)
            e = T(empty)
            try:
                expect(e).to_be_visible()
            except AssertionError:
                raise AssertionError(f"{t}: {empty} not visible; testids in panel: " + str(body().evaluate("b => [...b.querySelectorAll('[data-testid]')].map(x => x.dataset.testid).slice(0, 12)")))
            assert "vx-empty" in (e.get_attribute("class") or ""), f"{t}: not the shared empty state"
            assert e.locator(".vx-empty-title").inner_text().strip(), f"{t}: empty state without a title"
    check("empty panels use the shared empty state (icon, one title line, a short body)", shared_empty_states)

    def actions_appear_when_useful():
        tab("notifications")
        assert T("notif-mark-read").count() == 0 and T("notif-clear-all").count() == 0
        pg.evaluate("()=>window.__harness.notify({appId:'chat', appName:'Messages', title:'Asha', body:'Tonight?'})"); pg.wait_for_timeout(400)
        expect(T("notif-mark-read")).to_be_visible(); expect(T("notif-clear-all")).to_be_visible()
        expect(body().locator(".panel-meta")).to_have_text("1 new")
        T("notif-mark-read").click(); pg.wait_for_timeout(300)
        assert T("notif-mark-read").count() == 0, "Mark all read stays after everything is read"
        expect(body().locator(".panel-meta")).to_have_text("1")
        tab("clipboard")
        assert T("clip-clear").count() == 0
        pg.evaluate("()=>window.__harness.clipboardCopyExternal({kind:'text', text:'hello there'})"); pg.wait_for_timeout(400)
        expect(T("clip-clear")).to_be_visible()
        tab("screenshot")
        assert T("shot-clear").count() == 0
        pg.evaluate("()=>window.__harness.addShot({w:320,h:200})"); pg.wait_for_timeout(500)
        tab("screenshot"); expect(T("shot-clear")).to_be_visible()
        for t in ("notifications", "clipboard", "screenshot"):
            tab(t)
            assert inside('[data-testid="view-expanded"]') == [], f"{t} with content: outside the island"
    check("header actions appear only when they can do something", actions_appear_when_useful)

    def music_and_lyrics_share_the_now_playing_row():
        pg.evaluate("a=>window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:20000, status:'paused', artworkUrl:a})", SVG)
        pg.evaluate("()=>window.__harness.setLyricsReply({synced:'[00:01.00]one\\n[00:30.00]two\\n', plain:null, instrumental:false, source:'LRCLIB'})")
        tab("music")
        m = T("track-title").bounding_box()
        assert T("music-panel").locator(".transport").count() == 1
        assert inside('[data-testid="view-expanded"]') == []
        tab("lyrics")
        l = pg.locator('[data-testid="view-expanded"] .title').first.bounding_box()
        assert abs(m["y"] - l["y"]) <= 10, f"title moves {m['y'] - l['y']:.0f}px between Music and Lyrics"
        assert abs(m["x"] - l["x"]) <= 24, f"title moves {m['x'] - l['x']:.0f}px sideways"
    check("Music and Lyrics put cover, titles and controls in the same top row", music_and_lyrics_share_the_now_playing_row)

    def progress_bar_writes_only_visible_changes():
        tab("music")
        pg.evaluate("a=>window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:20000, status:'playing', artworkUrl:a})", SVG)
        pg.wait_for_timeout(500)
        writes = pg.evaluate("""() => new Promise((done) => { const fill = document.querySelector('[data-testid=music-panel] .bar .fill, [data-testid=music-panel] .fill');
          let n = 0; const mo = new MutationObserver((m) => { n += m.length; }); mo.observe(fill, { attributes: true, attributeFilter: ['style'] });
          setTimeout(() => { mo.disconnect(); done(n); }, 1000); })""")
        assert 1 <= writes <= 12, f"{writes} style writes to the progress fill in one second"
    check("the progress bar writes only when it visibly moves (a 200 s track: a few writes per second)", progress_bar_writes_only_visible_changes)

    def daylight_panels():
        pg.evaluate("()=>window.__harness.patchSettings({appearance:{theme:'light'}})"); pg.wait_for_timeout(400)
        for t in ("notifications", "clipboard", "screenshot", "widgets", "transfers", "assistant"):
            tab(t)
            c = body().locator(".panel-title").evaluate("e => getComputedStyle(e).color")
            r = int(c.split("(")[1].split(",")[0])
            assert r < 80, f"{t}: title colour {c} in Daylight"
        pg.evaluate("()=>window.__harness.patchSettings({appearance:{theme:'dark'}})")
    check("panel titles follow Daylight", daylight_panels)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

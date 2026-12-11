"""Dynamic Island shell (redesign stage 2): fixed sizes, header and More menu, motion, and no frames while idle or
hidden. Run against `npm run dev` (test backend)."""
import json
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
SVG = ("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='300' height='300'>"
       "<rect width='300' height='300' fill='%23d86aa5'/></svg>")
LRC = "[00:01.00]first line\n[00:03.00]second line\n[00:05.00]third line\n[00:30.00]last line\n"
TABS = ["music", "lyrics", "assistant", "notifications", "clipboard", "screenshot", "widgets", "transfers"]
# Counts animation frames the page asks for; installed before any app code runs.
RAF_COUNTER = "window.__raf=0;const __r=window.requestAnimationFrame.bind(window);window.requestAnimationFrame=(cb)=>{window.__raf++;return __r(cb)};"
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
    ctx.add_init_script(RAF_COUNTER)
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
    isl = pg.locator('[data-testid="island"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    box = lambda: isl.bounding_box()
    away = lambda: (pg.mouse.move(5, 500), pg.keyboard.press("Escape"), pg.wait_for_timeout(900))

    def expand():
        isl.hover(); pg.wait_for_timeout(900)
        if isl.get_attribute("data-expanded") != "true":
            pg.evaluate("window.__harness.emitIslandToggle()"); pg.wait_for_timeout(900)

    def fits(view_testid):
        bad = inside_island(view_testid)
        assert bad == [], f"{view_testid} overflows the pill: {bad}"

    def inside_island(view_testid):
        """Every visible element of the collapsed view lies inside the island's box (no overflow)."""
        return pg.evaluate("""(id) => { const i = document.querySelector('[data-testid=island]').getBoundingClientRect();
          const out = []; for (const el of document.querySelectorAll(`[data-testid=${id}] *`)) {
            const r = el.getBoundingClientRect(); if (!r.width || !r.height) continue;
            if (r.left < i.left - 0.5 || r.right > i.right + 0.5 || r.top < i.top - 0.5 || r.bottom > i.bottom + 0.5) out.push(`${el.className || el.tagName} ${[r.left, r.top, r.right, r.bottom].map(Math.round)} in ${[i.left, i.top, i.right, i.bottom].map(Math.round)}`);
          } return out; }""", view_testid)

    def idle_is_quiet():
        pg.mouse.move(5, 500); pg.wait_for_timeout(600)
        assert [round(box()["width"]), round(box()["height"])] == [176, 34], box()
        before = pg.evaluate("window.__raf"); pg.wait_for_timeout(1000)
        frames = pg.evaluate("window.__raf") - before
        assert frames == 0, f"{frames} animation frames in one idle second"
    check("idle: 176 x 34 pill that asks for no animation frames", idle_is_quiet)

    def no_glow():
        assert pg.evaluate("getComputedStyle(document.querySelector('[data-testid=island]'), '::before').content") in ("none", "normal")
    check("no decorative glow layer on the island", no_glow)

    def media_without_art():
        pg.evaluate("()=>window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:6000, status:'paused'})")
        pg.wait_for_timeout(700)
        expect(T("view-media")).to_be_visible()
        assert round(box()["height"]) == 38, box()
        assert T("view-media").locator('[data-testid="artwork"]').count() == 0, "placeholder artwork shown without a cover"
        fits("view-media")
    check("media without a cover: 38 px, no placeholder art, nothing overflows", media_without_art)

    def collapsed_views_share_one_height():
        pg.evaluate("a=>window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:6000, status:'paused', artworkUrl:a})", SVG)
        pg.wait_for_timeout(600)
        seen = {"view-media": round(box()["height"])}
        fits("view-media")
        pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", LRC)
        pg.evaluate("a=>window.__harness.setSession({title:'Second', artist:'The Testers', durationMs:200000, positionMs:4000, status:'paused', artworkUrl:a})", SVG)
        expect(T("view-lyrics")).to_be_visible(timeout=3000); pg.wait_for_timeout(600)
        seen["view-lyrics"] = round(box()["height"]); fits("view-lyrics")
        pg.evaluate("()=>window.__harness.notify({appId:'chat', appName:'Messages', title:'Asha', body:'Are we still on for tonight?'})")
        expect(T("view-notification")).to_be_visible(); pg.wait_for_timeout(600)
        seen["view-notification"] = round(box()["height"]); fits("view-notification")
        T("notif-preview-dismiss").click(); pg.mouse.move(5, 500); pg.wait_for_timeout(600)
        pg.evaluate("()=>window.__harness.addShot({w:640,h:400})")
        expect(T("view-screenshot")).to_be_visible(); pg.wait_for_timeout(600)
        seen["view-screenshot"] = round(box()["height"]); fits("view-screenshot")
        T("toast-dismiss").click(); pg.mouse.move(5, 500); pg.wait_for_timeout(700)
        pg.evaluate("()=>window.__harness.emitAssistant('thinking')")
        expect(T("view-assistant")).to_be_visible(); pg.wait_for_timeout(600)
        seen["view-assistant"] = round(box()["height"]); fits("view-assistant")
        pg.evaluate("()=>window.__harness.emitAssistant('idle')"); pg.wait_for_timeout(300)
        dev = pg.evaluate("()=>window.__harness.connect.seedDevice('Nord', true)")
        pg.evaluate("a=>window.__harness.connect.phoneOffers(a, [{name:'holiday-2026.jpg', size:10000000}])", dev)
        expect(T("view-transfer")).to_be_visible(); pg.wait_for_timeout(600)
        seen["view-transfer"] = round(box()["height"]); fits("view-transfer")
        assert set(seen.values()) == {38}, seen
        assert pg.evaluate("document.querySelector('[data-testid=island]').scrollLeft") == 0, "the island was scrolled sideways"
    check("every collapsed view with content is 38 px tall and stays inside the pill", collapsed_views_share_one_height)

    def one_size_for_every_tab():
        expand()
        sizes = {}
        for t in TABS:
            T(f"tab-{t}").click()
            pg.wait_for_timeout(40)
            early = [round(box()["width"]), round(box()["height"])]
            pg.wait_for_timeout(300)
            sizes[t] = [round(box()["width"]), round(box()["height"])]
            assert early == sizes[t], f"{t}: the island moved while switching ({early} -> {sizes[t]})"
        assert all(v == [540, 300] for v in sizes.values()), sizes
    check("expanded: every tab is 540 x 300 and switching never resizes", one_size_for_every_tab)

    def header_is_labelled():
        tabs = T("view-expanded").locator('[role="tab"]')
        for i in range(tabs.count()):
            t = tabs.nth(i)
            assert t.get_attribute("aria-label") and t.get_attribute("data-tip") == t.get_attribute("aria-label")
        tools = T("view-expanded").locator(".bar-top button")
        assert all(tools.nth(i).get_attribute("title") is None for i in range(tools.count())), "native title tooltips remain"
        assert T("view-expanded").locator('.bar-top [data-testid="btn-quit"]').count() == 0, "Quit is still in the header"
    check("header: tabs labelled with tooltips, no native titles, Quit not in the header", header_is_labelled)

    def more_menu_holds_quit():
        T("btn-more").click(); pg.wait_for_timeout(200)
        expect(T("overflow-menu")).to_be_visible()
        expect(T("btn-quit")).to_be_focused()
        pg.keyboard.press("Escape"); pg.wait_for_timeout(250)
        assert T("overflow-menu").count() == 0
        assert isl.get_attribute("data-expanded") == "true", "Escape on the menu also collapsed the island"
        T("btn-more").click(); pg.wait_for_timeout(200)
        b0 = box(); pg.mouse.click(b0["x"] + 60, b0["y"] + 200); pg.wait_for_timeout(250)
        assert T("overflow-menu").count() == 0, "an outside click left the menu open"
        assert pg.evaluate("window.__harness.quitCalls") == 0
        T("btn-more").click(); pg.wait_for_timeout(200); T("btn-quit").click(); pg.wait_for_timeout(200)
        assert pg.evaluate("window.__harness.quitCalls") == 1
    check("More menu: holds Quit, closes on Escape (island stays open) and outside click, Quit still works", more_menu_holds_quit)

    def interruptible():
        away()
        rest = box()["width"]
        samples = pg.evaluate("""() => new Promise((done) => {
          const el = document.querySelector('[data-testid=island]'); const w = [];
          window.__harness.emitIslandToggle();
          setTimeout(() => window.__harness.emitIslandToggle(), 90);
          const t0 = performance.now();
          const tick = () => { w.push(el.getBoundingClientRect().width); if (performance.now() - t0 < 900) requestAnimationFrame(tick); else done(w); };
          requestAnimationFrame(tick); })""")
        peak = max(samples)
        assert 200 < peak < 540, f"expected a reversal before reaching full width, peak {peak}"
        jumps = max(abs(a - b) for a, b in zip(samples, samples[1:]))
        assert jumps < 60, f"the size jumped {jumps:.0f} px in one frame"
        assert abs(samples[-1] - rest) < 2, (samples[-1], rest)
    check("expanding then collapsing mid-way reverses smoothly from where it is", interruptible)

    def frames_pause_while_hidden():
        pg.evaluate("l=>window.__harness.setLyricsReply({synced:l, plain:null, instrumental:false, source:'LRCLIB'})", LRC)
        pg.evaluate("a=>window.__harness.setSession({title:'Playing', artist:'The Testers', durationMs:200000, positionMs:2000, status:'playing', artworkUrl:a})", SVG)
        pg.wait_for_timeout(800)
        before = pg.evaluate("window.__raf"); pg.wait_for_timeout(1000)
        visible = pg.evaluate("window.__raf") - before
        assert visible > 20, f"only {visible} frames while lyrics play on screen"
        pg.evaluate("()=>window.__harness.patchSettings({island:{visibility:'auto',autoHideDelayMs:300}})")
        pg.mouse.move(5, 500)
        expect(pg.locator(".stage")).to_have_attribute("data-hide-phase", "hidden", timeout=4000)
        pg.wait_for_timeout(400)
        before = pg.evaluate("window.__raf"); pg.wait_for_timeout(1000)
        hidden = pg.evaluate("window.__raf") - before
        assert hidden <= 2, f"{hidden} frames per second while the island is hidden"
        pg.evaluate("()=>window.__harness.patchSettings({island:{visibility:'always'}})")
        expect(pg.locator(".stage")).to_have_attribute("data-hide-phase", "visible", timeout=4000)
        pg.wait_for_timeout(500)
        before = pg.evaluate("window.__raf"); pg.wait_for_timeout(600)
        assert pg.evaluate("window.__raf") - before > 10, "frame loops did not resume after the island came back"
    check("lyrics frames run while visible, stop while Auto-Hide has the island away, and resume", frames_pause_while_hidden)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    ctx.close()

    # Reduced motion: the shell snaps, content only fades.
    def reduced_motion():
        rctx = b.new_context(viewport={"width": 900, "height": 520}, reduced_motion="reduce")
        rp = rctx.new_page(); rp.goto(BASE + "/index.html"); rp.wait_for_selector('[data-testid="island"]')
        ri = rp.locator('[data-testid="island"]'); rp.mouse.move(5, 500); rp.wait_for_timeout(400)
        widths = rp.evaluate("""() => new Promise((done) => { const el = document.querySelector('[data-testid=island]');
          window.__harness.emitIslandToggle(); const w = []; let n = 0;
          const tick = () => { w.push(el.getBoundingClientRect().width); if (++n < 4) requestAnimationFrame(tick); else done(w); };
          requestAnimationFrame(tick); })""")
        assert all(abs(w - 540) < 1 for w in widths), widths
        anim = rp.evaluate("getComputedStyle(document.querySelector('[data-testid=view-expanded]')).animationName")
        assert anim == "island-fade-in", anim
        rctx.close()
    check("reduced motion: the island snaps to size and content fades without sliding", reduced_motion)

    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

"""A part of a page that fails takes only its own place down, is written to VEX's log and can be tried again.
Run against `npm run dev` (test backend)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:500])

SHOTS = "Object.keys(localStorage).find(k => k.includes('shot'))"

with sync_playwright() as p:
    b = p.chromium.launch()
    def page(url, w=640, h=400):
        pg = b.new_context(viewport={"width": w, "height": h}).new_page()
        pg.goto(BASE + url); pg.wait_for_function("()=>window.__harness"); return pg
    said = lambda pg: pg.evaluate("window.__harness.problems")

    def one_panel():
        pg = page("/index.html"); T = lambda t: pg.locator(f'[data-testid="{t}"]')
        pg.evaluate("window.__harness.addShot({w:40,h:30})"); pg.wait_for_timeout(100)
        good = pg.evaluate(f"localStorage.getItem({SHOTS})")
        pg.evaluate("window.__harness.emitIslandToggle()"); T("tab-screenshot").click(); expect(T("shot-edit")).to_have_count(1); T("tab-music").click()
        pg.evaluate(f"""() => {{ const k = {SHOTS}, v = JSON.parse(localStorage.getItem(k)); delete v.items[0].view; localStorage.setItem(k, JSON.stringify(v)); }}""")
        T("tab-screenshot").click()
        expect(T("oops")).to_contain_text("stopped working"); assert len(said(pg)) == 1 and "TypeError" in said(pg)[0], said(pg)
        T("tab-assistant").click(); expect(T("oops")).to_have_count(0); expect(T("btn-settings")).to_be_visible()
        T("tab-screenshot").click(); expect(T("oops")).to_be_visible()
        pg.evaluate(f"v => localStorage.setItem({SHOTS}, v)", good)
        T("oops-again").click(); expect(T("shot-edit")).to_have_count(1)
        pg.close()
    check("island: a panel that fails leaves the rest alone, and comes back when tried again", one_panel)

    def a_whole_page():
        for url in ("/index.html", "/settings.html", "/launcher.html", "/hub.html", "/lens.html"):
            pg = page(url); pg.wait_for_timeout(300)
            pg.evaluate("window.__harness.patchSettings({appearance: {accentSource: 'custom', customAccent: {}}})"); pg.wait_for_timeout(200)
            o = pg.locator('[data-testid="oops"]'); expect(o).to_be_visible()
            box, size = o.bounding_box(), pg.viewport_size
            assert box["x"] >= 0 and box["x"] + box["width"] <= size["width"] and box["y"] >= 0 and box["y"] + box["height"] <= size["height"], (url, box)
            assert said(pg), url
            assert pg.locator('[data-testid="oops-close"]').count() == (url in ("/launcher.html", "/lens.html")), url
            pg.close()
    check("every page says so instead of being empty", a_whole_page)

    def overlay():
        pg = page("/overlay.html?i=0"); pg.wait_for_timeout(300)
        pg.evaluate("window.__harness.patchSettings({appearance: null, screenshot: null})"); pg.wait_for_timeout(200)
        if pg.locator('[data-testid="oops"]').count():
            assert pg.evaluate("window.__harness.screenshotCalls").count({"type": "regionCancel"}) >= 1
        pg.close()
    check("a selection that fails gives the screen back", overlay)

    def unhandled():
        pg = page("/settings.html")
        pg.evaluate("() => { void Promise.reject(new Error('nobody caught this')); setTimeout(() => { throw new Error('nor this'); }, 0); window.dispatchEvent(new ErrorEvent('error', {message: 'ResizeObserver loop completed with undelivered notifications.'})); }"); pg.wait_for_timeout(200)
        got = " | ".join(said(pg)); assert "nobody caught this" in got and "nor this" in got and "ResizeObserver" not in got and len(said(pg)) == 2, got
        pg.close()
    check("errors nobody handles are written down too", unhandled)
    b.close()

print(f"\n{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

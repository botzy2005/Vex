"""Running apps widget checks (run against `npm run dev`, simulated process list)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:600])

with sync_playwright() as p:
    b = p.chromium.launch()
    pg = b.new_context(viewport={"width": 1100, "height": 760}).new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.goto(BASE + "/hub.html"); pg.wait_for_selector('[data-testid="hub"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    H = lambda js, *a: pg.evaluate(js, *a)
    row = lambda exe: pg.locator(f'[data-testid="pr-row"][data-exe="{exe}"]')
    order = lambda: [r.get_attribute("data-exe") for r in T("pr-row").all()]

    def fresh():
        H("()=>window.__harness.hub.reset()")
        H("l=>window.__harness.hub.setLayout(l)", {"version": 1, "widgets": [{"kind": "procs", "size": "m", "pinned": False}]})
        pg.reload(); pg.wait_for_selector('[data-testid="widget-procs"][data-view="ready"]')

    def lists():
        fresh()
        assert order()[:2] == ["chrome.exe", "Code.exe"], order()
        expect(row("chrome.exe")).to_contain_text("Google Chrome 24 processes")
        expect(row("chrome.exe")).to_contain_text("2.1 GB")
        expect(row("chrome.exe")).to_contain_text("6.2%")
        assert row("svchost.exe").locator('[data-testid="pr-end"]').count() == 0, "parts of Windows offer no End"
    check("lists apps by memory, and offers no End for parts of Windows", lists)

    def sorts():
        fresh()
        T("pr-sort-cpu").click()
        assert order()[0] == "blender.exe", order()
        pg.wait_for_timeout(900)
        pg.reload(); pg.wait_for_selector('[data-testid="widget-procs"][data-view="ready"]')
        expect(T("pr-sort-cpu")).to_have_attribute("aria-pressed", "true")
    check("sorting by CPU is remembered", sorts)

    def asks_first():
        fresh()
        row("Spotify.exe").hover(); row("Spotify.exe").locator('[data-testid="pr-end"]').click()
        expect(T("pr-ask")).to_contain_text("End Spotify? Unsaved work in it is lost.")
        expect(T("pr-cancel")).to_be_focused()
        H("()=>window.__harness.procs.set([])"); pg.wait_for_timeout(1500)
        expect(T("pr-ask")).to_be_visible()  # a refresh does not move the question away
        pg.keyboard.press("Escape")
        assert H("()=>window.__harness.procs.ends") == [], "cancelling ends nothing"
    check("End asks first, starts on Cancel, and stays put while the list refreshes", asks_first)

    def ends():
        fresh()
        row("Spotify.exe").hover(); row("Spotify.exe").locator('[data-testid="pr-end"]').click()
        T("pr-confirm").click()
        expect(T("pr-note")).to_have_text("Spotify ended")
        expect(row("Spotify.exe")).to_have_count(0)
        assert H("()=>window.__harness.procs.ends") == ["Spotify.exe"]
        H("()=>window.__harness.procs.failEnd('Windows did not allow it: Access is denied.')")
        row("Code.exe").hover(); row("Code.exe").locator('[data-testid="pr-end"]').click(); T("pr-confirm").click()
        expect(T("pr-note")).to_contain_text("Visual Studio Code was not ended. Windows did not allow it")
        expect(row("Code.exe")).to_have_count(1)
    check("confirming ends the app; a refusal is explained", ends)

    def quiet_when_hidden():
        fresh()
        H("l=>window.__harness.hub.setLayout(l)", {"version": 1, "widgets": []}); pg.wait_for_timeout(600)
        n = H("()=>window.__harness.procs.reads"); pg.wait_for_timeout(3500)
        assert H("()=>window.__harness.procs.reads") == n, "still reading after the card was removed"
    check("reading stops when the card is gone", quiet_when_hidden)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"\n{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

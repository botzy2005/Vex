"""Widgets Hub (redesign stage 6): one accent button at a time, suggestions on a sparse board that add a widget in
one click, sentence-case card titles without heavy shadows, Mica only when the native side confirms it, and no
sideways overflow in either theme. Run against `npm run dev` (test backend)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


def L(*kinds, size="s"):
    return {"version": 1, "widgets": [{"kind": k, "size": size, "pinned": False} for k in kinds]}


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 1100, "height": 760})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/hub.html"); pg.wait_for_selector('[data-testid="hub"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')

    def fresh(layout=None):
        pg.wait_for_timeout(500)  # let any debounced widget save land before resetting
        pg.evaluate("()=>window.__harness.hub.reset()")
        if layout is not None: pg.evaluate("l=>window.__harness.hub.setLayout(l)", layout)
        pg.reload(); pg.wait_for_selector('[data-testid="hub"]'); pg.wait_for_timeout(300)

    def primary(t): return "vx-btn--primary" in (T(t).get_attribute("class") or "") or T(t).evaluate("e=>e.classList.contains('primary')")

    def one_accent():
        fresh(L("notes", "pomodoro"))
        assert primary("hub-add") and not primary("hub-customise"), "Add should be the one accent button"
        T("hub-customise").click(); pg.wait_for_timeout(150)
        assert primary("hub-customise") and not primary("hub-add"), "while customising, Done should be the accent"
        T("hub-customise").click(); pg.wait_for_timeout(150)
        assert primary("hub-add")
    check("one accent button at a time (Add, or Done while customising)", one_accent)

    def suggestions_on_sparse_board():
        fresh(L("notes"))
        items = pg.locator('[data-testid="hub-suggest"] [data-testid="suggest-item"]')
        expect(T("hub-suggest")).to_be_visible()
        n = items.count()
        assert 1 <= n <= 6, n
        kinds = items.evaluate_all("els=>els.map(e=>e.dataset.kind)")
        assert "notes" not in kinds and "welcome" not in kinds, kinds
        first = kinds[0]
        assert items.first.get_attribute("aria-label").startswith("Add "), items.first.get_attribute("aria-label")
        items.first.click(); pg.wait_for_timeout(300)
        expect(pg.locator(f'[data-testid="widget-card"][data-kind="{first}"]')).to_have_count(1)
        assert first not in pg.locator('[data-testid="suggest-item"]').evaluate_all("els=>els.map(e=>e.dataset.kind)")
        pg.reload(); pg.wait_for_selector('[data-testid="hub"]'); pg.wait_for_timeout(300)
        expect(pg.locator(f'[data-testid="widget-card"][data-kind="{first}"]')).to_have_count(1)
    check("a sparse board suggests widgets that add in one click and persist", suggestions_on_sparse_board)

    def suggestions_hide():
        fresh(L("notes", "pomodoro", "countdown"))
        expect(T("hub-suggest")).to_have_count(0)
        fresh(L("notes"))
        expect(T("hub-suggest")).to_have_count(1)
        T("hub-customise").click(); pg.wait_for_timeout(150)
        expect(T("hub-suggest")).to_have_count(0)
        T("hub-customise").click(); pg.wait_for_timeout(150)
        T("hub-add").click(); pg.wait_for_timeout(150)
        expect(T("hub-suggest")).to_have_count(0)
    check("suggestions stay out of the way on a full board, while customising and with the gallery open", suggestions_hide)

    def card_titles():
        fresh(L("notes", "pomodoro"))
        t = pg.locator('[data-testid="widget-card"] .card-title').first
        st = t.evaluate("e=>{const s=getComputedStyle(e);return {tt:s.textTransform, ls:s.letterSpacing}}")
        assert st["tt"] == "none", st
        shadow = pg.locator('[data-testid="widget-card"]').first.evaluate("e=>getComputedStyle(e).boxShadow")
        assert shadow == "none", shadow
    check("card titles are sentence case and cards carry no drop shadow", card_titles)

    def customise_outline():
        T("hub-customise").click(); pg.wait_for_timeout(200)
        style = pg.locator('[data-testid="widget-card"]').first.evaluate("e=>getComputedStyle(e).borderTopStyle")
        assert style == "dashed", style
        T("hub-customise").click(); pg.wait_for_timeout(150)
    check("customise mode marks cards with a dashed outline", customise_outline)

    def pomodoro_does_not_leak():
        # the Pomodoro widget's own accent once leaked onto every primary button in the window (unscoped CSS),
        # leaving Add widget and New note transparent once a Pomodoro card had loaded
        fresh(L("pomodoro", "notes"))
        pg.wait_for_selector('.pomo')
        bg = T("hub-add").evaluate("e=>getComputedStyle(e).backgroundColor")
        assert bg != "rgba(0, 0, 0, 0)", bg
        assert bg == T("pomo-start").evaluate("e=>getComputedStyle(e).backgroundColor"), "Pomodoro focus colour should match the accent"
    check("the Pomodoro widget's button colour stays inside its card", pomodoro_does_not_leak)

    def pomodoro_fits_while_customising():
        fresh(L("pomodoro", "notes"))
        pg.wait_for_selector('.pomo')
        T("hub-customise").click(); pg.wait_for_timeout(400)
        m = pg.evaluate("""()=>{const g=s=>document.querySelector(s).getBoundingClientRect();const main=g('.pomo-main'),side=g('.pomo-side'),ring=g('.pomo-ring'),t=g('.pomo-time');
            return {sideTop:side.top-main.top, sideBottom:main.bottom-side.bottom, timeW:ring.width-t.width}}""")
        assert m["sideTop"] >= -1 and m["sideBottom"] >= -1, m
        assert m["timeW"] >= 0, m
        T("hub-customise").click(); pg.wait_for_timeout(150)
    check("the Pomodoro timer still fits its card in customise mode", pomodoro_fits_while_customising)

    def mica():
        assert pg.evaluate("document.documentElement.dataset.material") == "solid"
        reqs = pg.evaluate("window.__harness.materialRequests")
        assert reqs and reqs[-1]["mica"] is True, reqs
        assert not pg.evaluate("getComputedStyle(document.body).backgroundColor").endswith(", 0)")
        pg.evaluate("window.__harness.setMicaSupported(true)")
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'solid'}})"); pg.wait_for_timeout(200)
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'mica'}})"); pg.wait_for_timeout(300)
        assert pg.evaluate("document.documentElement.dataset.material") == "mica"
        assert pg.evaluate("getComputedStyle(document.body).backgroundColor") == "rgba(0, 0, 0, 0)"
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'solid'}})"); pg.wait_for_timeout(300)
        assert pg.evaluate("document.documentElement.dataset.material") == "solid"
        pg.evaluate("window.__harness.setMicaSupported(false)")
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'mica'}})"); pg.wait_for_timeout(200)
    check("the hub stays solid until Mica is confirmed, and Solid turns it off", mica)

    def no_overflow():
        fresh(L("notes", "pomodoro", "countdown", "calendar", "worldclock", "sysmon"))
        for theme in ("dark", "light"):
            pg.evaluate(f"window.__harness.patchSettings({{appearance:{{theme:'{theme}'}}}})"); pg.wait_for_timeout(250)
            for w in (1100, 720):
                pg.set_viewport_size({"width": w, "height": 760}); pg.wait_for_timeout(200)
                over = pg.evaluate("()=>document.documentElement.scrollWidth-document.documentElement.clientWidth")
                assert over <= 1, f"{theme} at {w}px: {over}px sideways overflow"
        pg.evaluate("window.__harness.patchSettings({appearance:{theme:'dark'}})")
        pg.set_viewport_size({"width": 1100, "height": 760})
    check("no sideways overflow in either theme at wide and narrow sizes", no_overflow)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    fresh()
    b.close()

print(f"{sum(results)}/{len(results)} hub redesign checks passed")
sys.exit(0 if all(results) else 1)

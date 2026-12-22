"""Settings window (redesign stage 5): grouped sidebar with icons, one page header per page, setting cards with an
aligned control column, section headings above labels, Mica only when confirmed, and an Appearance Studio on a
neutral desk. Run against `npm run dev` (test backend)."""
import json
import re
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
PAGES = ["appearance", "island", "music", "assistant", "notifications", "clipboard", "screenshot", "lens", "launcher", "routines", "connect", "general", "developer", "about"]
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


def rgb(css):
    return [float(x) for x in re.findall(r"[\d.]+", css)[:3]]


def luma(css):
    r, g, b = rgb(css)
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 1000, "height": 700})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/settings.html"); pg.wait_for_selector('[data-testid="settings"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')

    def sidebar():
        groups = pg.locator("aside .nav-group")
        assert groups.count() == 3, groups.count()
        assert [groups.nth(i).locator(".nav-label").inner_text() for i in range(3)] == ["Island", "Features", "System"]
        for name in PAGES:
            btn = T(f"page-{name}")
            assert btn.locator("svg").count() == 1, f"{name}: no icon"
        assert T("page-appearance").get_attribute("aria-current") == "page"
        T("page-island").click(); pg.wait_for_timeout(200)
        assert T("page-island").get_attribute("aria-current") == "page" and T("page-appearance").get_attribute("aria-current") is None
    check("sidebar: three labelled groups, an icon per page, the current page marked", sidebar)

    def page_headers_and_cards():
        for name in PAGES:
            T(f"page-{name}").click(); pg.wait_for_timeout(250)
            head = T("page-head")
            assert head.locator("h2").inner_text().strip(), f"{name}: no title"
            assert head.locator(".page-desc").inner_text().strip(), f"{name}: no description"
            assert pg.locator("main h2").count() == 1, f"{name}: {pg.locator('main h2').count()} page titles"
            over = pg.evaluate("() => { const m = document.querySelector('main'); return m.scrollWidth - m.clientWidth; }")
            assert over <= 1, f"{name}: content is {over}px wider than the page"
            rights = pg.evaluate("() => [...document.querySelectorAll('main .row')].map(r => { const c = r.querySelector('.row-control').getBoundingClientRect(); const rr = r.getBoundingClientRect(); return Math.round(rr.right - c.right); })")
            assert len(set(rights)) <= 1, f"{name}: controls end at different places {sorted(set(rights))}"
    check("every page: one titled header with a description, no sideways overflow, controls aligned on the right", page_headers_and_cards)

    def control_column():
        T("page-island").click(); pg.wait_for_timeout(250)
        lefts = pg.evaluate("""() => [...document.querySelectorAll('main .row')].map(r => {
            const cols = getComputedStyle(r).gridTemplateColumns.split(' ').map(parseFloat); return Math.round(cols[1]); })""")
        assert min(lefts) >= 300, f"control column narrower than 300px: {lefts}"
        ok = [l for l in lefts if l == 300]
        assert len(ok) >= len(lefts) - 2, f"most rows should share the 300px column: {lefts}"
    check("settings rows share a fixed 300px control column (wider only for a wide control)", control_column)

    def headings_above_labels():
        T("page-island").click(); pg.wait_for_timeout(250)
        h3 = float(pg.eval_on_selector("main h3", "e => parseFloat(getComputedStyle(e).fontSize)"))
        label = float(pg.eval_on_selector("main .row-label", "e => parseFloat(getComputedStyle(e).fontSize)"))
        w_h3 = int(pg.eval_on_selector("main h3", "e => getComputedStyle(e).fontWeight"))
        w_label = int(pg.eval_on_selector("main .row-label", "e => getComputedStyle(e).fontWeight"))
        assert h3 > label and w_h3 >= w_label, (h3, label, w_h3, w_label)
    check("section headings are larger than the settings under them", headings_above_labels)

    def styled_selects():
        T("page-island").click(); pg.wait_for_timeout(250)
        sel = T("monitor")
        assert sel.evaluate("e => getComputedStyle(e).appearance") == "none"
        assert sel.bounding_box()["height"] >= 31.5
        sel.focus(); pg.keyboard.press("ArrowDown")  # still a native control: keyboard works
    check("dropdowns are native controls styled like the other inputs", styled_selects)

    def toggles_outline_when_off():
        T("page-music").click(); pg.wait_for_timeout(250)
        on = pg.locator('.toggle[data-on="true"]').first.evaluate("e => getComputedStyle(e).backgroundColor")
        T("page-connect").click(); pg.wait_for_timeout(250)
        off = pg.locator('.toggle[data-on="false"]').first
        assert off.evaluate("e => getComputedStyle(e).backgroundColor") == "rgba(0, 0, 0, 0)"
        assert not on.endswith(", 0)")
    check("toggles: outlined when off, filled with the accent when on", toggles_outline_when_off)

    def solid_until_confirmed():
        assert pg.evaluate("document.documentElement.dataset.material") == "solid"
        assert luma(pg.evaluate("getComputedStyle(document.body).backgroundColor")) >= 0 and not pg.evaluate("getComputedStyle(document.body).backgroundColor").endswith(", 0)")
        reqs = pg.evaluate("window.__harness.materialRequests")
        assert reqs and reqs[-1] == {"mica": True, "dark": True}, reqs  # asked for Mica (the default) with the dark tint
    check("Mica is asked for by default but the window stays solid until it is confirmed (Windows 10)", solid_until_confirmed)

    def mica_when_supported():
        pg.evaluate("window.__harness.setMicaSupported(true)")
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'solid'}})"); pg.wait_for_timeout(200)
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'mica'}})"); pg.wait_for_timeout(300)
        assert pg.evaluate("document.documentElement.dataset.material") == "mica"
        assert pg.evaluate("getComputedStyle(document.body).backgroundColor") == "rgba(0, 0, 0, 0)"
        assert pg.evaluate("getComputedStyle(document.querySelector('aside')).backgroundColor") == "rgba(0, 0, 0, 0)"
        pg.evaluate("window.__harness.patchSettings({appearance:{theme:'light'}})"); pg.wait_for_timeout(300)
        assert pg.evaluate("window.__harness.materialRequests").pop() == {"mica": True, "dark": False}, "Mica tint does not follow Daylight"
        T("page-appearance").click(); pg.wait_for_timeout(200)
        pg.locator('[data-testid="window-material"] button', has_text="Solid").click(); pg.wait_for_timeout(300)
        assert pg.evaluate("document.documentElement.dataset.material") == "solid"
        assert not pg.evaluate("getComputedStyle(document.body).backgroundColor").endswith(", 0)")
        pg.evaluate("window.__harness.patchSettings({appearance:{theme:'dark', windowMaterial:'mica'}})")
    check("Mica on Windows 11: backdrop shows through, tint follows the theme, Solid turns it off", mica_when_supported)

    def studio_is_neutral():
        T("page-appearance").click(); pg.wait_for_timeout(300)
        desk = pg.eval_on_selector(".pv-desk", "e => getComputedStyle(e).backgroundImage")
        for r, g, bb in [tuple(map(float, m)) for m in re.findall(r"rgb\(([\d.]+), ([\d.]+), ([\d.]+)\)", desk)]:
            assert max(r, g, bb) - min(r, g, bb) < 24, f"the preview desk is tinted: {desk}"
        day = T("preset-daylight").locator(".preset-swatch").evaluate("e => getComputedStyle(e).backgroundColor")
        mid = T("preset-midnight").locator(".preset-swatch").evaluate("e => getComputedStyle(e).backgroundColor")
        assert luma(day) > 0.8 and luma(mid) < 0.2, (day, mid)
    check("Appearance Studio: neutral preview desk; each preset card shows its own scheme", studio_is_neutral)

    def narrow_window_stacks():
        pg.set_viewport_size({"width": 700, "height": 700}); pg.wait_for_timeout(300)
        for name in ("island", "assistant", "launcher"):
            T(f"page-{name}").click(); pg.wait_for_timeout(250)
            over = pg.evaluate("() => { const m = document.querySelector('main'); return m.scrollWidth - m.clientWidth; }")
            assert over <= 1, f"{name}: {over}px sideways overflow at the minimum width"
        pg.set_viewport_size({"width": 1000, "height": 700})
    check("at the window's minimum width the cards stack without sideways scrolling", narrow_window_stacks)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

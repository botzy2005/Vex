"""VEX Connect window (redesign stage 8): Mica only when confirmed, an On/Off label beside the switch, an outlined
switch when off, a status line with a dot, one accent action per phone (quiet Rename / Disconnect / Remove), and no
sideways overflow at the window's minimum width in either theme. Run against `npm run dev` (test backend)."""
import re
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 560, "height": 720})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/connect.html"); pg.wait_for_selector('[data-testid="cx-root"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    css = lambda loc, prop: loc.evaluate(f"e=>getComputedStyle(e).{prop}")

    def fresh():
        pg.evaluate("()=>window.__harness.connect.reset()")
        pg.evaluate("localStorage.clear()")
        pg.reload(); pg.wait_for_selector('[data-testid="cx-root"]')

    def pair(name):
        T("cx-pair").click(); T("cx-qr").wait_for()
        pg.evaluate("n=>window.__harness.connect.phoneScans(n)", name); T("cx-sas").wait_for()
        T("cx-yes").click(); pg.evaluate("()=>window.__harness.connect.phoneAnswers(true)"); T("cx-done").click()
        pg.wait_for_timeout(150)

    def switch_label():
        fresh()
        expect(T("cx-enabled-label")).to_have_text("Off")
        tog = T("cx-enabled")
        assert css(tog, "backgroundColor") == "rgba(0, 0, 0, 0)", "off switch should be outlined"
        assert css(tog, "borderTopStyle") == "solid" and css(tog, "borderTopWidth") == "1px"
        T("cx-enabled-label").click(); T("cx-pair").wait_for()
        expect(T("cx-enabled-label")).to_have_text("On")
        assert tog.get_attribute("aria-checked") == "true"
        pg.wait_for_timeout(300)  # the fill transitions in
        assert css(tog, "backgroundColor") != "rgba(0, 0, 0, 0)", css(tog, "backgroundColor")
    check("the switch says On or Off, is outlined when off, and its label toggles it", switch_label)

    def status_line():
        st = T("cx-listening")
        assert st.get_attribute("data-on") == "true"
        assert st.locator(".cx-dot").count() == 1
        assert "Listening" in st.inner_text()
    check("the listening status has a dot and stays one line of text", status_line)

    def one_accent_per_row():
        pair("Pixel")
        dev = T("cx-device").first
        dev_id = dev.get_attribute("data-id")
        pg.evaluate("id=>window.__harness.connect.setConnected(id,true)", dev_id); pg.wait_for_timeout(200)
        primaries = dev.locator(".cx-btn.primary")
        assert primaries.count() == 1 and primaries.first.get_attribute("data-testid") == "cx-send", primaries.count()
        for t in ("cx-rename", "cx-disconnect", "cx-remove"):
            assert "quiet" in (dev.locator(f'[data-testid="{t}"]').get_attribute("class") or ""), t
            assert css(dev.locator(f'[data-testid="{t}"]'), "backgroundColor") == "rgba(0, 0, 0, 0)", t
        pg.evaluate("id=>window.__harness.connect.setConnected(id,false)", dev_id); pg.wait_for_timeout(200)
        send = dev.locator('[data-testid="cx-send"]')
        expect(send).to_be_disabled()
        assert send.get_attribute("title").startswith("Connect the phone first")
    check("each phone has one accent action (Send files); the rest are quiet", one_accent_per_row)

    def phone_comes_first():
        expect(T("cx-pair")).to_have_text("Pair another phone")
        assert "quiet" in T("cx-pair").get_attribute("class")
        assert pg.locator(".cx-card").first.evaluate("(c, d) => !!(d.compareDocumentPosition(c) & 4)", T("cx-device").first.element_handle()), "a card is above the paired phone"
    check("a paired phone comes first, pairing another one is a quiet button beside the heading", phone_comes_first)

    def mica():
        assert pg.evaluate("document.documentElement.dataset.material") == "solid"
        reqs = pg.evaluate("window.__harness.materialRequests")
        assert reqs and reqs[-1]["mica"] is True, reqs
        assert not css(pg.locator("body"), "backgroundColor").endswith(", 0)")
        pg.evaluate("window.__harness.setMicaSupported(true)")
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'solid'}})"); pg.wait_for_timeout(200)
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'mica'}})"); pg.wait_for_timeout(300)
        assert pg.evaluate("document.documentElement.dataset.material") == "mica"
        assert css(pg.locator("body"), "backgroundColor") == "rgba(0, 0, 0, 0)"
        card = css(T("cx-device").first, "backgroundColor")
        alpha = float(re.findall(r"[\d.]+", card.split("/")[-1] if "/" in card else card)[-1]) if ("/" in card or "rgba" in card) else 1.0
        assert 0.5 <= alpha < 1, f"cards should keep a translucent veil under Mica: {card}"
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'solid'}})"); pg.wait_for_timeout(300)
        assert pg.evaluate("document.documentElement.dataset.material") == "solid"
        pg.evaluate("window.__harness.setMicaSupported(false)")
        pg.evaluate("window.__harness.patchSettings({appearance:{windowMaterial:'mica'}})"); pg.wait_for_timeout(200)
    check("the window stays solid until Mica is confirmed, and Solid turns it off", mica)

    def no_overflow():
        for theme in ("dark", "light"):
            pg.evaluate(f"window.__harness.patchSettings({{appearance:{{theme:'{theme}'}}}})"); pg.wait_for_timeout(250)
            for w in (560, 440):
                pg.set_viewport_size({"width": w, "height": 720}); pg.wait_for_timeout(200)
                over = pg.evaluate("()=>document.documentElement.scrollWidth-document.documentElement.clientWidth")
                assert over <= 1, f"{theme} at {w}px: {over}px sideways overflow"
        pg.evaluate("window.__harness.patchSettings({appearance:{theme:'dark'}})")
        pg.set_viewport_size({"width": 560, "height": 720})
    check("no sideways overflow at the minimum window width in either theme", no_overflow)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    fresh()
    b.close()

print(f"{sum(results)}/{len(results)} connect redesign checks passed")
sys.exit(0 if all(results) else 1)

"""Design foundations (redesign stage 1): every window follows the scheme, text sizes come from the type scale, and the
component gallery renders under all six presets. Run against `npm run dev` (test backend)."""
import json
import sys
from playwright.sync_api import sync_playwright

BASE = "http://localhost:1420"
SCALE = {10, 11, 12, 13, 15, 19, 24, 28, 40}
SVG = ("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='300' height='300'>"
       "<rect width='300' height='300' fill='%23d86aa5'/></svg>")
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:500])


def settings_script(theme, extra=None):
    s = {"appearance": {"theme": theme, "accentSource": "custom", "customAccent": "#5b6cd6" if theme == "light" else "#a5b4fc"},
         "connect": {"enabled": True}, "notifications": {"enabled": True}, "clipboard": {"enabled": True}}
    if extra:
        s.update(extra)
    return f"try{{localStorage.setItem('islet-test-settings', {json.dumps(json.dumps(s))})}}catch(e){{}}"


LUMA = """(el) => { const c = getComputedStyle(el).backgroundColor.match(/[\\d.]+/g).map(Number);
  const [r, g, b] = c; return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255; }"""

# Font sizes of every element that renders text of its own. Lyric text is excluded: its size is the user's lyrics-size
# setting and the fit-to-island logic, not the type scale.
SIZES = """(skip) => { const out = new Set(); for (const el of document.querySelectorAll('body *')) {
  if (skip && el.closest(skip)) continue;
  if (![...el.childNodes].some(n => n.nodeType === 3 && n.textContent.trim())) continue;
  if (!el.getBoundingClientRect().width) continue;
  out.add(parseFloat(getComputedStyle(el).fontSize)); } return [...out]; }"""

with sync_playwright() as p:
    b = p.chromium.launch()

    for theme in ("dark", "light"):
        ctx = b.new_context(viewport={"width": 1100, "height": 760})
        ctx.add_init_script(settings_script(theme))
        pg = ctx.new_page()
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
        shot = pg.evaluate("()=>window.__harness.addShot({w:320,h:200})")

        for page, ready in (("settings.html", '[data-testid="settings"]'), ("hub.html", '[data-testid="hub"]'),
                            ("launcher.html", ".lx"), ("connect.html", ".cx"), (f"editor.html?id={shot}", ".ed")):
            def window_follows_scheme(page=page, ready=ready):
                pg.goto(BASE + "/" + page); pg.wait_for_selector(ready); pg.wait_for_timeout(400)
                assert pg.evaluate("document.documentElement.dataset.theme") == theme
                body = pg.evaluate(LUMA, pg.locator("body").element_handle()) if page != "launcher.html" else \
                    pg.evaluate(LUMA, pg.locator(".lx-panel").element_handle())
                assert (body > 0.8) if theme == "light" else (body < 0.2), f"background luminance {body:.2f}"
            check(f"{theme}: {page.split('?')[0]} follows the scheme", window_follows_scheme)

            def sizes_on_scale(page=page):
                if page.startswith("launcher"):
                    pg.keyboard.type("no"); pg.wait_for_timeout(500)
                off = sorted(s for s in pg.evaluate(SIZES, None) if s not in SCALE)
                assert not off, f"sizes outside the scale: {off}"
            check(f"{theme}: {page.split('?')[0]} text sizes come from the type scale", sizes_on_scale)

        def connect_toggle_uses_accent():
            pg.goto(BASE + "/connect.html"); pg.wait_for_selector(".cx-toggle")
            bg = pg.eval_on_selector(".cx-toggle", "e => getComputedStyle(e).backgroundColor")
            want = "rgb(91, 108, 214)" if theme == "light" else "rgb(165, 180, 252)"
            assert bg == want, f"toggle {bg}"
        check(f"{theme}: Connect window draws its on-state in the accent", connect_toggle_uses_accent)

        def island_scheme_and_scale():
            pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
            pg.evaluate("a=>window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:6000, status:'paused', artworkUrl:a})", SVG)
            pg.evaluate("()=>window.__harness.notify({appId:'mail', appName:'Mail', title:'Invoice', body:'Ready'})")
            isl = pg.locator('[data-testid="island"]'); isl.hover(); pg.wait_for_timeout(900)
            if isl.get_attribute("data-expanded") != "true":
                pg.evaluate("window.__harness.emitIslandToggle()"); pg.wait_for_timeout(900)
            assert pg.locator(".stage").get_attribute("data-theme") == theme
            for tab in ("music", "notifications", "clipboard", "screenshot", "widgets"):
                pg.locator(f'[data-testid="tab-{tab}"]').click(); pg.wait_for_timeout(500)
                off = sorted(s for s in pg.evaluate(SIZES, ".peek, .lyrics-view, .compact-letters, .swap, .face-preview") if s not in SCALE)
                assert not off, f"{tab}: sizes outside the scale: {off}"
        check(f"{theme}: island tabs use the type scale", island_scheme_and_scale)

        def artwork_scrim_matches_scheme():
            pg.locator('[data-testid="tab-music"]').click(); pg.wait_for_timeout(600)
            scrim = pg.eval_on_selector(".media-scrim", "e => getComputedStyle(e).backgroundImage")
            light_scrim = "rgba(250, 250, 252" in scrim
            assert light_scrim == (theme == "light"), scrim
            title = pg.eval_on_selector(".music-panel .title", "e => getComputedStyle(e).color")
            r = int(title.split("(")[1].split(",")[0])
            assert (r < 60) if theme == "light" else (r > 200), f"title colour {title}"
        check(f"{theme}: the artwork backdrop keeps the scheme's text readable", artwork_scrim_matches_scheme)

        check(f"{theme}: no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
        ctx.close()

    def transparent_windows_keep_a_transparent_canvas():
        # A color-scheme on the root of a transparent window would give it Chromium's dark default backdrop.
        pg = b.new_page()
        for page in ("index.html", "launcher.html", "lens.html", "overlay.html"):
            pg.goto(BASE + "/" + page); pg.wait_for_timeout(400)
            cs = pg.evaluate("getComputedStyle(document.documentElement).colorScheme")
            bg = pg.evaluate("getComputedStyle(document.body).backgroundColor")
            assert cs == "normal", f"{page}: color-scheme {cs}"
            assert page == "index.html" or bg == "rgba(0, 0, 0, 0)", f"{page}: body background {bg}"
        pg.close()
    check("transparent windows (island, launcher, overlay) set no color-scheme", transparent_windows_keep_a_transparent_canvas)

    # Daylight with an accent picked for dark themes: the island draws it darkened enough to read.
    def pale_accent_is_darkened_on_daylight():
        ctx = b.new_context(viewport={"width": 900, "height": 400})
        ctx.add_init_script(settings_script("light", {"appearance": {"theme": "light", "accentSource": "custom", "customAccent": "#5eead4"}}))
        pg = ctx.new_page(); pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
        accent = pg.eval_on_selector(".stage", "e => getComputedStyle(e).getPropertyValue('--accent').trim()")
        assert accent.lower() != "#5eead4" and accent.startswith("#"), accent
        ctx.close()
    check("Daylight darkens a pale accent instead of drawing it at 1.5:1", pale_accent_is_darkened_on_daylight)

    def gallery_renders_all_presets():
        pg = b.new_page(viewport={"width": 1500, "height": 900})
        errors = []
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.goto(BASE + "/design.html"); pg.wait_for_selector('[data-testid="ds-daylight"]')
        for preset in ("midnight", "graphite", "aurora", "ember", "notch", "daylight"):
            panel = pg.locator(f'[data-testid="ds-{preset}"]')
            assert panel.locator(".vx-btn").count() >= 5, preset
            accent = panel.evaluate("e => getComputedStyle(e).getPropertyValue('--accent').trim()")
            btn = panel.locator('.vx-btn[data-variant="primary"]').evaluate("e => getComputedStyle(e).backgroundColor")
            h = accent.lstrip("#"); want = f"rgb({int(h[0:2],16)}, {int(h[2:4],16)}, {int(h[4:6],16)})"
            assert btn == want, f"{preset}: primary {btn} vs accent {accent}"
        assert pg.locator('[data-testid="ds-daylight"]').get_attribute("data-theme") == "light"
        assert not errors, errors
        tip = pg.locator('.vx-icon-btn[aria-label="Notifications"]').first
        assert tip.get_attribute("data-tip") == "Notifications"
    check("component gallery: six presets, primary buttons in each accent, labelled icon buttons", gallery_renders_all_presets)

    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

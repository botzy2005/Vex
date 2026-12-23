"""Nothing may scroll sideways that is only meant to scroll up and down. The test browser hides scrollbars, Windows does not:
five pixels too many showed as a bar along the bottom of Lens."""
import sys
from playwright.sync_api import sync_playwright

BASE = "http://localhost:1420"
# Rows that scroll sideways on purpose.
MEANT = ("itx-chips",)
JS = """(meant) => [...document.querySelectorAll('*')].filter((e) => {
  const o = getComputedStyle(e).overflowX;
  return (o === 'auto' || o === 'scroll') && e.clientWidth > 0 && e.scrollWidth > e.clientWidth && !meant.some((m) => e.classList.contains(m)) && e.tagName !== 'PRE';
}).map((e) => `${e.className || e.tagName}: ${e.scrollWidth} in ${e.clientWidth}`)"""
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


with sync_playwright() as p:
    b = p.chromium.launch()

    def page(path, w, h):
        pg = b.new_context(viewport={"width": w, "height": h}).new_page()
        pg.goto(BASE + path); pg.wait_for_function("()=>window.__harness"); pg.wait_for_timeout(400)
        return pg

    def wide(pg, where=""):
        r = pg.evaluate(JS, list(MEANT))
        return [f"{where} {x}" for x in r]

    def settings():
        pg = page("/settings.html", 680, 480); bad = []
        for tab in pg.locator("aside nav button").all():
            tab.click(); pg.wait_for_timeout(120); bad += wide(pg, tab.inner_text())
        assert not bad, bad
    check("settings: every page, at the smallest window", settings)

    def hub():
        pg = page("/hub.html", 900, 700); bad = []
        for size in "sml":
            pg.evaluate("l=>window.__harness.hub.setLayout(l)", {"version": 1, "widgets": [{"kind": k, "size": size, "pinned": False} for k in ("calendar", "notes", "pomodoro", "sysmon", "countdown", "worldclock", "procs")]})
            pg.wait_for_timeout(500); bad += wide(pg, size)
        assert not bad, bad
    check("widgets hub: every widget in every size", hub)

    def island():
        pg = page("/index.html", 700, 420); pg.evaluate("window.__harness.emitIslandToggle()"); pg.wait_for_timeout(700); bad = []
        for tab in pg.locator('[data-testid^="tab-"]').all():
            tab.click(); pg.wait_for_timeout(250); bad += wide(pg, tab.get_attribute("data-testid"))
        assert not bad, bad
    check("island: every panel", island)

    def launcher():
        pg = page("/launcher.html", 780, 560); bad = wide(pg, "empty")
        pg.keyboard.type("o"); pg.wait_for_timeout(500); bad += wide(pg, "results")
        assert not bad, bad
    check("launcher: empty and with results", launcher)

    def others():
        bad = []
        for path, w, h in (("/lens.html", 460, 700), ("/lens.html", 380, 420), ("/connect.html", 620, 480), ("/welcome.html", 760, 600)):
            bad += wide(page(path, w, h), path)
        assert not bad, bad
    check("Lens, VEX Connect and the introduction", others)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

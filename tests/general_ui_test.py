"""Settings > General: Start with Windows follows what Windows really says, errors are shown, the data folder and the
version are there. Run against `npm run dev` (test backend)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:500])

with sync_playwright() as p:
    b = p.chromium.launch()
    pg = b.new_page(viewport={"width": 1000, "height": 700})
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/settings.html"); pg.wait_for_selector('[data-testid="settings"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    H = lambda js: pg.evaluate("()=>window.__harness." + js)
    def show(): T("page-about").click(); T("page-general").click()

    def on_and_off():
        show()
        expect(T("startup")).to_have_attribute("aria-checked", "false")
        T("startup").click()
        expect(T("startup")).to_have_attribute("aria-checked", "true")
        assert H("startup") == "on"
        T("startup").click()
        expect(T("startup")).to_have_attribute("aria-checked", "false")
        assert T("startup-note").count() == 0
    check("the switch turns starting with Windows on and off", on_and_off)

    def blocked():
        H("setStartup('blocked')"); show()
        expect(T("startup")).to_have_attribute("aria-checked", "false")
        expect(T("startup-note")).to_contain_text("Task Manager")
        T("startup").click()
        expect(T("startup")).to_have_attribute("aria-checked", "true")
        assert T("startup-note").count() == 0
    check("switched off in Task Manager: says so, and can be allowed again", blocked)

    def notices_outside_change():
        H("setStartup('off')")
        pg.evaluate("()=>window.dispatchEvent(new Event('focus'))")
        expect(T("startup")).to_have_attribute("aria-checked", "false")
    check("a change made in Windows shows when the window gets focus", notices_outside_change)

    def failure_and_unsupported():
        H("setStartup('off', 'Windows could not change the startup list (5).')"); show()
        T("startup").click()
        expect(T("startup-error")).to_contain_text("could not change")
        expect(T("startup")).to_have_attribute("aria-checked", "false")
        H("setStartup('unsupported')"); show()
        expect(T("startup")).to_be_disabled()
        expect(T("startup-note")).to_contain_text("Only available on Windows")
    check("a failure is shown and the switch stays truthful; unsupported is disabled", failure_and_unsupported)

    def introduction():
        show(); T("open-welcome").click(); pg.wait_for_timeout(50)
        assert H("data.calls")[-1] == {"do": "welcome"}
    check("the introduction can be shown again", introduction)

    def data_and_version():
        T("page-data").click()
        expect(T("data-dir")).to_contain_text("com.vex.desktop")
        T("open-data").click(); pg.wait_for_timeout(50)
        assert H("dataDirOpens") == 1
        T("page-about").click()
        expect(T("version")).to_have_text("0.0.0-test")
    check("the data folder can be opened and About shows the version", data_and_version)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"\n{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

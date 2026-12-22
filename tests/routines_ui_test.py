"""Settings > Routines: make, change, run, switch off and delete a routine; mistakes and failed steps are shown.
Run against `npm run dev` (test backend)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:500])

with sync_playwright() as p:
    b = p.chromium.launch()
    pg = b.new_page(viewport={"width": 1000, "height": 760})
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/settings.html"); pg.wait_for_selector('[data-testid="settings"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    book = lambda: pg.evaluate("()=>window.__harness.routines.book")
    T("page-routines").click()

    def make():
        expect(T("rt-empty")).to_be_visible()
        T("rt-new").click()
        expect(T("rt-name")).to_be_focused()
        T("rt-save").click()
        expect(T("rt-problem")).to_contain_text("name")
        T("rt-name").fill("Study")
        T("rt-save").click()
        expect(T("rt-problem")).to_contain_text("at least one step")
        T("rt-add").select_option("openApp")
        T("rt-save").click()
        expect(T("rt-problem")).to_contain_text("Choose an app")
        T("rt-app").select_option(label="Notion")
        T("rt-add").select_option("openPath")
        T("rt-pick-file").click()
        expect(T("rt-path")).to_have_text("D:\\Study\\Plan.docx")
        T("rt-add").select_option("timer")
        T("rt-minutes").fill("45")
        T("rt-save").click()
        expect(T("rt-item")).to_have_count(1)
        assert [s["type"] for s in book()["routines"][0]["steps"]] == ["openApp", "openPath", "timer"]
        assert book()["routines"][0]["trigger"] is None
        expect(T("rt-item")).to_contain_text("Notion, Plan.docx, 45 min timer")
        assert T("rt-enabled").count() == 0, "nothing to switch off when only the user starts it"
    check("a workspace is made step by step and mistakes are explained", make)

    def order():
        T("rt-edit").click()
        T("rt-down").nth(0).click()
        assert T("rt-step").evaluate_all("l=>l.map(e=>e.dataset.type)") == ["openPath", "openApp", "timer"]
        expect(T("rt-app")).to_have_value("notion")
        T("rt-remove").nth(0).click()
        expect(T("rt-minutes")).to_have_value("45")
        expect(T("rt-up").nth(0)).to_be_disabled()
        expect(T("rt-down").nth(1)).to_be_disabled()
        T("rt-cancel").click()
        assert len(book()["routines"][0]["steps"]) == 3, "cancel keeps the old one"
    check("steps move and go without mixing up their fields, and cancel changes nothing", order)

    def automatic():
        T("rt-edit").click()
        T("rt-trigger").select_option("time")
        T("rt-time").fill("08:30")
        for d in (5, 6): T(f"rt-day-{d}").click()
        assert T("rt-hours").count() == 0, "a set time needs no hours"
        T("rt-save").click()
        expect(T("rt-when")).to_have_text("At 08:30 on weekdays")
        assert book()["routines"][0]["trigger"] == {"type": "time", "minute": 510}
        T("rt-edit").click()
        T("rt-trigger").select_option("appOpened")
        T("rt-exe").fill("spotify.exe")
        T("rt-hours").click()
        T("rt-from").fill("18:00"); T("rt-to").fill("23:00")
        T("rt-save").click()
        expect(T("rt-when")).to_have_text("When spotify opens, 18:00 to 23:00, on weekdays")
        T("rt-enabled").click()
        expect(T("rt-enabled")).to_have_attribute("aria-checked", "false")
        assert book()["routines"][0]["enabled"] is False
    check("triggers, days and hours are kept, and it can be switched off", automatic)

    def run():
        T("rt-run").click()
        expect(T("rt-said")).to_have_text("Done")
        pg.evaluate("()=>window.__harness.routines.failNextRun('Notion: this app is no longer installed.')")
        T("rt-run").click()
        expect(T("rt-said")).to_have_text("2 of 3 steps done. Notion: this app is no longer installed.")
        expect(T("rt-log").locator("li")).to_have_count(2)
        expect(T("rt-log").locator("li").first).to_contain_text("no longer installed")
    check("running one says what happened, also when a step failed", run)

    def link():
        T("rt-edit").click()
        T("rt-add").select_option("openLink")
        T("rt-url").fill("file:///C:/x.exe")
        T("rt-save").click()
        expect(T("rt-problem")).to_contain_text("https://")
        T("rt-cancel").click()
    check("a link that is not a web page is refused", link)

    def delete():
        T("rt-edit").click()
        T("rt-delete").click()
        assert len(book()["routines"]) == 1, "asks first"
        expect(T("rt-delete-sure")).to_contain_text("Study")
        T("rt-delete-sure").click()
        expect(T("rt-empty")).to_be_visible()
        assert book()["routines"] == []
    check("deleting asks first", delete)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

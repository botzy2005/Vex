"""Settings > Data & backup: choose what goes in, see what a file holds before restoring, undo. Run against `npm run dev`
(test backend; what a file may contain is tested in Rust)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:500])

with sync_playwright() as p:
    b = p.chromium.launch()
    pg = b.new_page(viewport={"width": 1000, "height": 900})
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/settings.html?page=data"); pg.wait_for_selector('[data-testid="data"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    H = lambda js: pg.evaluate("()=>window.__harness.data." + js)

    def save():
        assert not T("backup-part-chats").is_checked(), "chats are private: only when chosen"
        T("backup-part-launcher").uncheck()
        T("backup-save").click()
        expect(T("backup-saved")).to_contain_text("VEX backup")
        assert H("calls")[-1] == {"do": "save", "parts": ["settings", "widgets", "routines"]}
        for part in ("settings", "widgets", "routines"): T(f"backup-part-{part}").uncheck()
        expect(T("backup-save")).to_be_disabled()
        T("backup-part-settings").check()
    check("saves only what is chosen; chats are not chosen by themselves", save)

    def save_fails():
        H("setSaveTo(null, 'The backup could not be saved: the disk is full')")
        T("backup-save").click()
        expect(T("backup-saved")).to_contain_text("disk is full")
        assert T("backup-saved").get_attribute("data-ok") == "false"
        H("setSaveTo(null)"); T("backup-save").click()
        expect(T("backup-saved")).to_have_count(0)
    check("a failure is told; a closed dialog says nothing", save_fails)

    def look_first():
        T("backup-open").click()
        expect(T("restore")).to_contain_text("6 widgets, 3 notes")
        expect(T("restore")).to_contain_text("Clipboard history turns on.")
        expect(T("restore")).to_contain_text("restored switched off")
        assert not any(c["do"] == "restore" for c in H("calls")), "nothing changes before Restore"
        T("restore-cancel").click(); expect(T("restore")).to_have_count(0)
    check("shows what is in the file, and what it would switch on, before anything changes", look_first)

    def restore_and_undo():
        T("backup-open").click(); T("restore-part-chats").uncheck(); T("restore-go").click()
        expect(T("backup-restored")).to_have_text("Restored.")
        assert H("calls")[-1] == {"do": "restore", "parts": ["settings", "widgets", "routines", "launcher"]}
        T("backup-undo").click()
        expect(T("backup-restored")).to_contain_text("as it was before")
        expect(T("backup-undo")).to_have_count(0)
    check("restores the chosen parts, and can be undone", restore_and_undo)

    def partly():
        H("setRestoreProblems(['The chats could not be saved.'])")
        T("backup-open").click(); T("restore-go").click()
        expect(T("backup-restored")).to_have_text("The chats could not be saved.")
        assert T("backup-restored").get_attribute("data-ok") == "false"
        H("setBackup('This is not a VEX backup, or it is damaged.')")
        T("backup-open").click()
        expect(T("backup-restored")).to_contain_text("not a VEX backup")
    check("what did not work is told; another file is refused", partly)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"\n{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

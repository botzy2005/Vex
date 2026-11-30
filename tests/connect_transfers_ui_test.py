"""VEX Connect transfers on the PC page (browser test backend plays the phone)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:600])

with sync_playwright() as p:
    b = p.chromium.launch()
    pg = b.new_context(viewport={"width": 560, "height": 900}).new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    pg.goto(BASE + "/connect.html"); pg.wait_for_selector('[data-testid="cx-root"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    H = lambda js, *a: pg.evaluate("a=>window.__harness.connect." + js, *a) if a else pg.evaluate("()=>window.__harness.connect." + js)
    calls = lambda: pg.evaluate("()=>window.__harness.connect.calls")

    def fresh(connected=True):
        pg.evaluate("()=>window.__harness.connect.reset()"); pg.evaluate("localStorage.clear()")
        pg.reload(); pg.wait_for_selector('[data-testid="cx-root"]')
        T("cx-enabled").click(); T("cx-pair").wait_for()
        T("cx-pair").click(); T("cx-qr").wait_for()
        pg.evaluate("n=>window.__harness.connect.phoneScans(n)", "OnePlus Nord"); T("cx-sas").wait_for()
        T("cx-yes").click(); pg.evaluate("()=>window.__harness.connect.phoneAnswers(true)"); T("cx-done").wait_for(); T("cx-done").click()
        dev = pg.evaluate("()=>window.__harness.connect.devices[0].id")
        if connected: pg.evaluate("id=>window.__harness.connect.setConnected(id, true)", dev)
        T("cx-device").wait_for()
        return dev

    def offer(dev, files=None):
        files = files or [{"name": "holiday.jpg", "size": 2_400_000}, {"name": "notes.txt", "size": 1_200}]
        return pg.evaluate("([d,f])=>window.__harness.connect.phoneOffers(d,f)", [dev, files])

    def nothing_before_pairing():
        pg.evaluate("()=>window.__harness.connect.reset()"); pg.evaluate("localStorage.clear()"); pg.reload()
        pg.wait_for_selector('[data-testid="cx-root"]'); T("cx-enabled").click(); T("cx-pair").wait_for()
        assert T("tx-panel").count() == 0 and T("cx-folder-card").count() == 0, "no transfer UI without a paired phone"
    check("no transfer section until a phone is paired", nothing_before_pairing)

    def empty_state():
        fresh()
        expect(T("tx-empty")).to_be_visible(); expect(T("tx-clear")).to_be_disabled()
        assert "Downloads" in T("cx-folder").inner_text()
    check("empty transfers and the default receive folder are shown", empty_state)

    def send_needs_a_connection():
        dev = fresh(connected=False)
        expect(T("cx-send")).to_be_disabled()
        pg.evaluate("id=>window.__harness.connect.setConnected(id, true)", dev)
        expect(T("cx-send")).to_be_enabled()
    check("Send files is disabled until the phone is connected", send_needs_a_connection)

    def send_flow():
        dev = fresh()
        T("cx-send").click()
        card = T("tx-card"); expect(card).to_have_count(1)
        assert card.get_attribute("data-state") == "waiting" and card.get_attribute("data-direction") == "send"
        assert "Waiting for OnePlus Nord to accept 2 files" in T("tx-headline").inner_text()
        assert "2 files" in T("tx-size").inner_text()
        key = card.get_attribute("data-key")
        pg.evaluate("k=>window.__harness.connect.advance(k, 1_200_000, 800_000)", key)
        expect(card).to_have_attribute("data-state", "active")
        assert T("tx-percent").inner_text() == "49%", T("tx-percent").inner_text()
        assert "800 kB/s" in T("tx-speed").inner_text() and "left" in T("tx-eta").inner_text()
        assert T("tx-bar").get_attribute("aria-valuenow") == "49"
        pg.evaluate("k=>window.__harness.connect.finish(k,'done')", key)
        expect(card).to_have_attribute("data-state", "done")
        assert "Sent 2 files to OnePlus Nord" in T("tx-headline").inner_text()
        assert T("tx-bar").count() == 0 and T("tx-cancel").count() == 0
    check("PC to phone: waiting, progress with speed and time left, then done", send_flow)

    def cancel_and_retry():
        dev = fresh(); T("cx-send").click()
        key = T("tx-card").get_attribute("data-key")
        pg.evaluate("k=>window.__harness.connect.advance(k, 500_000)", key)
        T("tx-cancel").click()
        expect(T("tx-card")).to_have_attribute("data-state", "cancelled")
        expect(T("tx-retry")).to_be_visible()
        T("tx-retry").click()
        expect(T("tx-card")).to_have_count(2)
        assert T("tx-card").first.get_attribute("data-state") == "waiting", "the retry is a new transfer, shown first"
        assert any(c.startswith("retry:") for c in calls())
    check("cancel stops a send and Retry starts a new one", cancel_and_retry)

    def failure_reason():
        dev = fresh(); T("cx-send").click()
        key = T("tx-card").get_attribute("data-key")
        pg.evaluate("k=>window.__harness.connect.finish(k,'failed','The connection to the phone was lost.')", key)
        expect(T("tx-reason")).to_have_text("The connection to the phone was lost.")
        assert "Could not send 2 files to OnePlus Nord" in T("tx-headline").inner_text()
        expect(T("tx-retry")).to_be_visible()
    check("a failure says why and offers Retry", failure_reason)

    def receive_accept():
        dev = fresh(); key = offer(dev)
        card = T("tx-card"); expect(card).to_have_attribute("data-state", "offered")
        assert "OnePlus Nord wants to send you 2 files" in T("tx-headline").inner_text()
        assert "holiday.jpg" in T("tx-files").inner_text() and "2.4 MB" in T("tx-files").inner_text()
        T("tx-accept").click()
        expect(card).to_have_attribute("data-state", "active")
        pg.evaluate("k=>window.__harness.connect.advance(k, 2_401_200, 2_000_000)", key)
        pg.evaluate("k=>window.__harness.connect.finish(k,'done')", key)
        expect(card).to_have_attribute("data-state", "done")
        assert "Received 2 files from OnePlus Nord" in T("tx-headline").inner_text()
        T("tx-folder").click()
        assert any(c.startswith("open:") for c in calls())
    check("phone to PC: the offer waits for you, Accept receives, Show in folder works", receive_accept)

    def receive_decline():
        dev = fresh(); offer(dev, [{"name": "a.bin", "size": 10}])
        T("tx-decline").click()
        expect(T("tx-card")).to_have_attribute("data-state", "declined")
        assert "You declined a.bin from OnePlus Nord" in T("tx-headline").inner_text()
        assert T("tx-retry").count() == 0
    check("declining an offer is final and not retryable", receive_decline)

    def hostile_names_are_text():
        dev = fresh(); offer(dev, [{"name": "<img src=x onerror=alert(1)>.txt", "size": 5}])
        assert T("tx-files").locator("img").count() == 0, "names are plain text, never markup"
        assert "<img" in T("tx-files").inner_text()
        assert not errors, errors
    check("a hostile file name is shown as text, not run as markup", hostile_names_are_text)

    def many_files():
        dev = fresh(); offer(dev, [{"name": f"f{i}.txt", "size": 10} for i in range(9)])
        expect(T("tx-files").locator("li")).to_have_count(5)  # four names plus "and 5 more"
        expect(T("tx-files")).to_contain_text("and 5 more")
    check("long file lists are shortened", many_files)

    def clear_history():
        dev = fresh(); key = offer(dev); T("tx-accept").click()
        key2 = offer(dev, [{"name": "z.txt", "size": 1}])
        pg.evaluate("k=>window.__harness.connect.finish(k,'done')", key)
        expect(T("tx-clear")).to_be_enabled(); T("tx-clear").click()
        expect(T("tx-card")).to_have_count(1)
        assert T("tx-card").get_attribute("data-state") == "offered", "unfinished work is kept"
        expect(T("tx-clear")).to_be_disabled()
    check("Clear history removes finished transfers only", clear_history)

    def order():
        dev = fresh(); k1 = offer(dev, [{"name": "one.txt", "size": 1}]); T("tx-decline").click()
        k2 = offer(dev, [{"name": "two.txt", "size": 1}])
        expect(T("tx-card")).to_have_count(2)
        keys = T("tx-card").evaluate_all("e=>e.map(x=>x.dataset.state)")
        assert keys == ["offered", "declined"], keys
    check("things waiting for you are listed before history", order)

    def change_folder():
        fresh()
        pg.evaluate("()=>window.__harness.connect.setNextFolder('E:\\\\Phone files')")
        T("cx-folder-change").click()
        expect(T("cx-folder")).to_have_text("E:\\Phone files")
        pg.evaluate("()=>window.__harness.connect.setNextFolder(null)")
        T("cx-folder-change").click(); pg.wait_for_timeout(150)
        expect(T("cx-folder")).to_have_text("E:\\Phone files")
    check("the receive folder can be changed, and a closed dialog changes nothing", change_folder)

    def errors_are_shown():
        dev = fresh(); key = offer(dev)
        pg.evaluate("()=>window.__harness.connect.failNext('Not enough free space on the drive.')")
        T("tx-accept").click()
        expect(T("cx-error")).to_have_text("Not enough free space on the drive.")
        expect(T("tx-card")).to_have_attribute("data-state", "offered")
    check("a refused action shows its message and leaves the offer waiting", errors_are_shown)

    def three_at_once():
        dev = fresh()
        T("cx-send").click(); T("cx-send").click(); T("cx-send").click()
        expect(T("tx-card")).to_have_count(3)
        T("cx-send").click()
        expect(T("cx-error")).to_contain_text("Three transfers")
        expect(T("tx-card")).to_have_count(3)
    check("a fourth simultaneous send is refused with a clear message", three_at_once)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors[:3])) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

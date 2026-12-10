"""Dynamic Island x VEX Connect transfers (run against `npm run dev`, test backend with the Connect stand-in)."""
import json, sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

ONLY = sys.argv[1] if len(sys.argv) > 1 else None

def check(name, fn):
    if ONLY and ONLY not in name: return
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:700])

MB = 1_000_000
PRESETS = {
    "midnight": dict(theme="dark", shape="pill", glassOpacity=0.92, cornerRadius=26, accentSource="artwork", customAccent="#a5b4fc"),
    "graphite": dict(theme="dark", shape="pill", glassOpacity=1, cornerRadius=22, accentSource="custom", customAccent="#c3c8d4"),
    "aurora": dict(theme="dark", shape="pill", glassOpacity=0.92, cornerRadius=32, accentSource="custom", customAccent="#5eead4"),
    "ember": dict(theme="dark", shape="pill", glassOpacity=0.94, cornerRadius=24, accentSource="custom", customAccent="#fb923c"),
    "notch": dict(theme="dark", shape="notch", glassOpacity=0.96, cornerRadius=20, accentSource="artwork", customAccent="#a5b4fc"),
    "daylight": dict(theme="light", shape="pill", glassOpacity=0.96, cornerRadius=26, accentSource="custom", customAccent="#5b6cd6"),
}

with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 900, "height": 700})
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    stage = pg.locator(".stage")
    isl = T("island")
    C = lambda js: pg.evaluate("()=>window.__harness.connect." + js)
    CA = lambda js, arg: pg.evaluate("a=>window.__harness.connect." + js, arg)
    patch = lambda d: pg.evaluate("d=>window.__harness.patchSettings(d)", d)
    phase = lambda: stage.get_attribute("data-hide-phase")
    settle = lambda ms=250: pg.wait_for_timeout(ms)

    def fresh(connect=True, extra=None):
        pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
        pg.evaluate("()=>localStorage.removeItem('islet-test-settings')")
        pg.reload(); pg.wait_for_selector('[data-testid="island"]'); settle(300)
        pg.mouse.move(5, 400)
        c = {"enabled": connect, "resultDelaySecs": 2}
        c.update(extra or {})
        patch({"connect": c}); settle(300)
        C("reset()")
        dev = C("seedDevice('Nord', true)") if connect else None
        settle()
        return dev

    def collapse():
        pg.mouse.move(5, 400); pg.keyboard.press("Escape"); settle(500)

    def expand_to_transfers():
        isl.click(); settle(600)
        if T("view-expanded").count() == 0: isl.click(); settle(600)
        if T("itx-panel").count() == 0 and T("itx-empty").count() == 0: T("tab-transfers").click(); settle(300)

    def kind(): return T("view-transfer").get_attribute("data-kind")

    # ------------------------------------------------------------ off by default / settings
    def off_means_nothing_runs():
        fresh(connect=False)
        expect(T("view-idle")).to_be_visible()
        assert pg.evaluate("()=>window.__harness.connect.islandFetches") == 0, "the island asked for transfers while Connect is off"
        isl.click(); settle(600)
        assert T("tab-transfers").count() == 0
    check("with VEX Connect off the island is unchanged: no Transfers tab, no requests", off_means_nothing_runs)

    def tab_only_when_on():
        fresh(); isl.click(); settle(600)
        expect(T("tab-transfers")).to_be_visible()
        collapse(); patch({"connect": {"islandTransfers": False}}); settle(300)
        isl.click(); settle(600)
        assert T("tab-transfers").count() == 0
        collapse(); patch({"connect": {"islandTransfers": True}})
    check("the Transfers tab exists only while Connect and the island option are on", tab_only_when_on)

    def no_timers_idle():
        fresh()
        pg.evaluate("()=>{window.__t=0;const o=window.setTimeout;window.setTimeout=function(){window.__t++;return o.apply(this,arguments)}}")
        pg.wait_for_timeout(1500)
        assert pg.evaluate("()=>window.__t") == 0, "timers while Connect is on and nothing is happening"
    check("no timers run while Connect is on and nothing is transferring", no_timers_idle)

    # ------------------------------------------------------------ started
    def offer_shows_and_is_answered_on_the_island():
        dev = fresh()
        key = CA("phoneOffers(a, [{name:'holiday.jpg', size:10000000}])", dev); settle(400)
        expect(T("view-transfer")).to_be_visible()
        assert kind() == "offer"
        expect(T("transfer-title")).to_have_text("Nord wants to send holiday.jpg")
        isl.click(); settle(700)
        expect(T("tx-badge")).to_have_text("1")
        expect(T("itx-name")).to_have_text("holiday.jpg")
        expect(T("itx-sub")).to_have_text("JPG image · Receiving from Nord")
        T("itx-accept").click(); settle(400)
        assert f"accept:{key}" in C("calls")
        expect(T("itx-state")).to_have_text("Receiving")
        assert T("itx-accept").count() == 0
    check("an incoming offer appears on the island and can be accepted from the Transfers tab", offer_shows_and_is_answered_on_the_island)

    def decline():
        dev = fresh()
        key = CA("phoneOffers(a, [{name:'x.pdf', size:5000000}])", dev); settle(400)
        isl.click(); settle(700)
        T("itx-decline").click(); settle(400)
        assert f"decline:{key}" in C("calls")
        expect(T("itx-state")).to_have_text("Declined")
    check("an offer can be declined from the island", decline)

    def pc_send_waits_then_runs():
        dev = fresh()
        key = CA("pcSends(a, [{name:'clip.mp4', size:50000000}])", dev); settle(400)
        assert kind() == "waiting"
        expect(T("transfer-title")).to_have_text("Waiting for Nord")
        assert T("transfer-bar").count() == 0
        CA("advance(a, 1000000)", key); settle(300)
        assert kind() == "active" and T("view-transfer").get_attribute("data-direction") == "send"
    check("a send from this PC shows Waiting, then active with the upload direction", pc_send_waits_then_runs)

    # ------------------------------------------------------------ progress
    def progress_compact_and_expanded():
        dev = fresh()
        key = CA("phoneOffers(a, [{name:'holiday.jpg', size:10000000}])", dev); settle(300)
        # accept from the Transfers tab, the way a user does
        isl.click(); settle(700); T("itx-accept").click(); settle(300); collapse()
        CA("advance(a[0], a[1])", [key, 4 * MB]); settle(300)
        assert kind() == "active"
        expect(T("transfer-percent")).to_have_text("40%")
        assert T("transfer-bar").get_attribute("aria-valuenow") == "40"
        assert "scaleX(0.4)" in T("transfer-bar").locator("i").get_attribute("style")
        CA("advance(a[0], a[1])", [key, 2 * MB]); settle(300)
        expect(T("transfer-percent")).to_have_text("60%")
        isl.click(); settle(700)
        expect(T("itx-percent")).to_have_text("60%")
        expect(T("itx-size")).to_have_text("6.0 MB of 10.0 MB")
        expect(T("itx-speed")).to_have_text("1.0 MB/s")
        expect(T("itx-eta")).to_have_text("4 s left")
        CA("advance(a[0], a[1])", [key, MB]); settle(300)
        expect(T("itx-size")).to_have_text("7.0 MB of 10.0 MB")
        assert T("itx-bar").get_attribute("aria-valuenow") == "70"
    check("progress, speed and time left update on the pill and in the Transfers tab", progress_compact_and_expanded)

    def burst_is_coalesced():
        dev = fresh()
        key = CA("pcSends(a, [{name:'big.bin', size:1000000000}])", dev); settle(300)
        before = pg.evaluate("()=>window.__harness.connect.islandFetches")
        pg.evaluate("k=>{for(let i=0;i<300;i++) window.__harness.connect.advance(k, 100000)}", key)
        settle(300)
        used = pg.evaluate("()=>window.__harness.connect.islandFetches") - before
        assert used <= 3, f"300 progress events caused {used} refreshes"
        expect(T("transfer-percent")).to_have_text("3%")
    check("a burst of 300 progress events costs at most a couple of refreshes", burst_is_coalesced)

    # ------------------------------------------------------------ ends
    def completed():
        dev = fresh()
        key = CA("phoneOffers(a, [{name:'holiday.jpg', size:10000000}])", dev); settle(300)
        isl.click(); settle(700); T("itx-accept").click(); settle(300); collapse()
        CA("advance(a[0], a[1])", [key, 10 * MB]); settle(200)
        CA("finish(a, 'done')", key); settle(400)
        assert kind() == "done"
        expect(T("transfer-title")).to_have_text("Received holiday.jpg")
        assert T("transfer-bar").count() == 0, "a finished transfer must not keep a progress bar"
        pg.wait_for_timeout(2600)
        expect(T("view-idle")).to_be_visible()
    check("a completed transfer shows a done result, then the island returns to idle after the delay", completed)

    def completed_quick_access():
        dev = fresh()
        key = CA("phoneOffers(a, [{name:'report.pdf', size:3000000}])", dev); settle(300)
        isl.click(); settle(700); T("itx-accept").click(); settle(300)
        CA("finish(a, 'done')", key); settle(400)
        expect(T("itx-state")).to_have_text("Done")
        expect(T("itx-percent")).to_have_text("100%")
        T("itx-folder").click(); settle(200)
        assert f"open:{key}" in C("calls")
    check("a received file can be opened in its folder from the island", completed_quick_access)

    def failed():
        dev = fresh()
        key = CA("pcSends(a, [{name:'clip.mp4', size:50000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [key, 5 * MB]); settle(200)
        CA("finish(a[0], 'failed', a[1])", [key, "Wi-Fi was lost"]); settle(400)
        assert kind() == "failed"
        expect(T("transfer-title")).to_have_text("Failed: clip.mp4")
        isl.click(); settle(700)
        expect(T("itx-state")).to_have_text("Failed")
        expect(T("itx-reason")).to_have_text("Wi-Fi was lost")
        assert T("itx-retry").count() == 1
        T("itx-retry").click(); settle(400)
        assert any(c.startswith("retry:") for c in C("calls"))
    check("a failed transfer says why and can be retried", failed)

    def cancelled():
        dev = fresh()
        key = CA("pcSends(a, [{name:'clip.mp4', size:50000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [key, 5 * MB]); settle(200)
        isl.click(); settle(700)
        T("itx-cancel").click(); settle(400)
        assert f"cancel:{key}" in C("calls")
        expect(T("itx-state")).to_have_text("Cancelled")
        collapse()
        # the user has seen the result in the panel, so the collapsed island does not repeat it
        expect(T("view-idle")).to_be_visible()
    check("an active transfer can be cancelled from the island; a result you have seen does not come back", cancelled)

    def unseen_cancel_result_shows_then_leaves():
        dev = fresh()
        key = CA("pcSends(a, [{name:'clip.mp4', size:50000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [key, 5 * MB]); settle(200)
        CA("finish(a, 'cancelled')", key); settle(400)
        assert kind() == "cancelled"
        expect(T("transfer-title")).to_have_text("Cancelled: clip.mp4")
        pg.wait_for_timeout(2600)
        expect(T("view-idle")).to_be_visible()
    check("a cancelled transfer you did not open shows its result and then leaves", unseen_cancel_result_shows_then_leaves)

    def action_error_is_visible():
        dev = fresh()
        key = CA("pcSends(a, [{name:'clip.mp4', size:50000000}])", dev); settle(300)
        isl.click(); settle(700)
        C("failNext('The phone is not reachable')")
        T("itx-cancel").click(); settle(400)
        expect(T("itx-error")).to_have_text("The phone is not reachable")
    check("an action that fails shows its error instead of doing nothing", action_error_is_visible)

    # ------------------------------------------------------------ several at once
    def several():
        dev = fresh()
        a = CA("pcSends(a, [{name:'one.mp4', size:40000000}])", dev)
        b2 = CA("pcSends(a, [{name:'two.jpg', size:8000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [a, 10 * MB]); CA("advance(a[0], a[1])", [b2, 4 * MB]); settle(300)
        expect(T("transfer-count")).to_have_text("2")
        isl.click(); settle(700)
        assert T("tx-chip").count() == 2
        first = T("itx-detail").get_attribute("data-key")
        T("tx-chip").nth(1).click(); settle(300)
        second = T("itx-detail").get_attribute("data-key")
        assert first != second
        # progress stays accurate for each
        assert second == b2
        expect(T("itx-name")).to_have_text("two.jpg")
        expect(T("itx-percent")).to_have_text("50%")
        expect(T("itx-size")).to_have_text("4.0 MB of 8.0 MB")
        T("tx-chip").nth(0).click(); settle(300)
        expect(T("itx-name")).to_have_text("one.mp4")
        expect(T("itx-percent")).to_have_text("25%")
        CA("finish(a, 'done')", a); settle(400)
        assert T("tx-chip").count() == 0 or T("tx-chip").count() == 1, "the finished one is no longer listed as in progress"
        assert T("itx-detail").count() == 1
    check("several transfers: count, switching between them and accurate progress", several)

    def finished_never_stuck_active():
        dev = fresh()
        keys = [CA("pcSends(a, [{name:'f%d.bin', size:20000000}])" % i, dev) for i in range(3)]
        settle(300)
        for k in keys: CA("advance(a[0], a[1])", [k, 20 * MB]); CA("finish(a, 'done')", k)
        settle(500)
        assert pg.evaluate("()=>window.__harness.connect.transfers.filter(t=>t.state==='active').length") == 0
        assert T("view-transfer").get_attribute("data-kind") == "done"
        assert T("transfer-count").count() == 0
        pg.wait_for_timeout(2700)
        expect(T("view-idle")).to_be_visible()
    check("completed transfers never stay in the active state and the count goes away", finished_never_stuck_active)

    # ------------------------------------------------------------ disconnect / reconnect
    def disconnect_and_reconnect():
        dev = fresh()
        a = CA("pcSends(a, [{name:'one.mp4', size:40000000}])", dev)
        b2 = CA("pcSends(a, [{name:'two.mp4', size:40000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [a, 10 * MB]); CA("advance(a[0], a[1])", [b2, 10 * MB]); settle(300)
        expect(T("transfer-count")).to_have_text("2")
        # the phone drops: the hub ends both as failed
        CA("setConnected(a, false)", dev)
        CA("finish(a[0], 'failed', a[1])", [a, "Connection lost"]); CA("finish(a[0], 'failed', a[1])", [b2, "Connection lost"]); settle(400)
        assert kind() == "failed"
        assert T("transfer-count").count() == 0 and T("transfer-bar").count() == 0
        # it comes back: a new transfer starts clean
        CA("setConnected(a, true)", dev)
        c = CA("pcSends(a, [{name:'three.mp4', size:10000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [c, 3 * MB]); settle(300)
        assert kind() == "active"
        expect(T("transfer-percent")).to_have_text("30%")
    check("a dropped phone ends its transfers as failed; after reconnecting a new one runs normally", disconnect_and_reconnect)

    # ------------------------------------------------------------ hiding
    def hidden_island_stays_hidden():
        dev = fresh()
        patch({"island": {"visibility": "auto", "autoHideDelayMs": 300}}); pg.wait_for_timeout(1300)
        assert phase() == "hidden", phase()
        key = CA("phoneOffers(a, [{name:'x.jpg', size:5000000}])", dev); pg.wait_for_timeout(800)
        assert phase() == "hidden", "a transfer revealed an island that Auto-Hide had hidden: " + str(phase())
        CA("finish(a[0], 'failed', a[1])", [key, "gone"]); pg.wait_for_timeout(600)
        assert phase() == "hidden"
    check("by default a transfer never reveals an Auto-Hide island", hidden_island_stays_hidden)

    def reveal_when_chosen():
        dev = fresh(extra={"revealOnTransfer": True})
        patch({"island": {"visibility": "auto", "autoHideDelayMs": 300}}); pg.wait_for_timeout(1300)
        assert phase() == "hidden", phase()
        CA("phoneOffers(a, [{name:'x.jpg', size:5000000}])", dev); pg.wait_for_timeout(800)
        assert phase() == "visible", phase()
        pg.wait_for_timeout(1500)
        assert phase() == "visible", "the island hid again while a transfer was waiting for an answer"
    check("with the option on, a transfer brings the island back and keeps it up while it is open", reveal_when_chosen)

    # ------------------------------------------------------------ other island behaviour
    def media_returns_after():
        dev = fresh()
        pg.evaluate("()=>window.__harness.setSession({title:'Song',artist:'A',status:'playing',positionMs:1000,durationMs:200000})"); settle(400)
        expect(T("view-media")).to_be_visible()
        key = CA("pcSends(a, [{name:'x.zip', size:5000000}])", dev); settle(400)
        expect(T("view-transfer")).to_be_visible()
        CA("finish(a, 'done')", key); settle(300)
        pg.wait_for_timeout(2600)
        expect(T("view-media")).to_be_visible()
    check("music keeps playing underneath: the pill returns to the media view after the result", media_returns_after)

    def idle_island_unchanged():
        fresh()
        expect(T("view-idle")).to_be_visible()
        isl.click(); settle(700)
        for tab in ("music", "lyrics", "assistant", "notifications", "clipboard", "screenshot", "widgets"):
            expect(T(f"tab-{tab}")).to_be_visible()
        T("tab-clipboard").click(); settle(300)
        expect(T("view-expanded")).to_be_visible()
    check("the other tabs and the idle island are unchanged", idle_island_unchanged)

    def six_presets():
        dev = fresh()
        key = CA("pcSends(a, [{name:'holiday.jpg', size:10000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [key, 4 * MB]); settle(300)
        for name, look in PRESETS.items():
            patch({"appearance": look}); settle(500)
            expect(T("view-transfer")).to_be_visible()
            assert float(isl.evaluate("e=>getComputedStyle(e).opacity")) > 0.9, name
            bar = T("transfer-bar").locator("i")
            bg = bar.evaluate("e=>getComputedStyle(e).backgroundColor")
            assert bg not in ("rgba(0, 0, 0, 0)", "transparent"), f"{name}: progress colour {bg}"
            box = T("view-transfer").bounding_box()
            assert box and box["width"] > 100 and box["x"] >= 0 and box["y"] >= 0, (name, box)
            assert T("transfer-title").evaluate("e=>e.scrollWidth<=e.clientWidth+1 || getComputedStyle(e).textOverflow==='ellipsis'"), name
            isl.click(); settle(700)
            expect(T("itx-bar")).to_be_visible()
            vb = pg.evaluate("()=>({w:innerWidth})")
            pb = T("itx-detail").bounding_box()
            assert pb and pb["x"] >= 0 and pb["x"] + pb["width"] <= vb["w"], (name, pb)
            collapse()
        patch({"appearance": PRESETS["midnight"]})
    check("the pill and the Transfers tab render correctly in all six appearance presets", six_presets)

    def pill_layout_is_sane():
        dev = fresh()
        key = CA("pcSends(a, [{name:'holiday-2026.jpg', size:10000000}])", dev); settle(300)
        CA("advance(a[0], a[1])", [key, 6_400_000]); settle(900)
        ib = isl.bounding_box(); tb = T("transfer-title").bounding_box(); lb = T("transfer-bar").bounding_box(); gb = T("view-transfer").locator(".tx-glyph").bounding_box()
        # the text sits inside the pill, vertically centred in the upper part, and the progress line is BELOW it, not on it
        assert ib["y"] <= tb["y"] and tb["y"] + tb["height"] <= ib["y"] + ib["height"], ("title outside the pill", ib, tb)
        assert tb["y"] + tb["height"] <= lb["y"] + 1, ("the progress line overlaps the title", tb, lb)
        assert lb["y"] + lb["height"] <= ib["y"] + ib["height"] + 1, ("the progress line is outside the pill", ib, lb)
        centre = tb["y"] + tb["height"] / 2
        assert abs(centre - (ib["y"] + ib["height"] / 2)) < ib["height"] * 0.3, ("title is not vertically centred", centre, ib)
        assert gb["x"] >= ib["x"] and gb["x"] + gb["width"] <= ib["x"] + ib["width"], "glyph outside the pill"
    check("the collapsed pill lays out correctly: title centred, progress line below it, everything inside", pill_layout_is_sane)

    # ------------------------------------------------------------ settings page
    def settings_page():
        pg.goto(BASE + "/settings.html"); pg.wait_for_selector("nav, button")
        pg.evaluate("()=>localStorage.removeItem('islet-test-settings')"); pg.reload(); pg.wait_for_selector("nav, button")
        pg.get_by_role("button", name="Phone").click()
        expect(T("cx-group-island")).to_be_visible()
        assert T("cx-set-island").get_attribute("aria-checked") == "true"
        assert T("cx-set-reveal").get_attribute("aria-checked") == "false"
        assert T("cx-set-delay").input_value() == "5"
        T("cx-set-reveal").click(); settle(200)
        assert T("cx-set-reveal").get_attribute("aria-checked") == "true"
        T("cx-set-delay").fill("12"); settle(200)
        s = json.loads(pg.evaluate("localStorage.getItem('islet-test-settings')"))["connect"]
        assert s["revealOnTransfer"] is True and s["resultDelaySecs"] == 12, s
        T("cx-set-island").click(); settle(200)
        assert T("cx-set-reveal").is_disabled() and T("cx-set-delay").is_disabled()
    check("Settings > Phone has the island options, they persist, and the dependent ones switch off", settings_page)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors[:3])) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

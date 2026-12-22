"""Collapsed-island status line checks (run against `npm run dev`): a running countdown on the Hub page shows on the island page."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:600])

with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 1100, "height": 760})
    hub = ctx.new_page(); isl = ctx.new_page()
    errors = []
    for q in (hub, isl):
        q.on("pageerror", lambda e: errors.append(str(e)))
        q.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    hub.goto(BASE + "/hub.html"); hub.wait_for_selector('[data-testid="hub"]')
    hub.evaluate("()=>window.__harness.hub.reset()")
    hub.evaluate("l=>window.__harness.hub.setLayout(l)", {"version": 1, "widgets": [{"kind": "countdown", "size": "m", "pinned": False}]})
    hub.reload(); hub.wait_for_selector('[data-testid="widget-countdown"]')
    isl.goto(BASE + "/index.html"); isl.wait_for_selector('[data-testid="island"]')
    I = lambda t: isl.locator(f'[data-testid="{t}"]')
    start = lambda: hub.locator('[data-testid="cd-preset"][data-ms="60000"]').click()

    H = lambda js: isl.evaluate("()=>window.__harness." + js)

    def idle_first():
        expect(I("view-idle")).to_be_visible()
        assert I("view-timer").count() == 0
    check("with no timer the island stays plain idle", idle_first)

    def shows():
        start()
        expect(I("view-timer")).to_be_visible(timeout=4000)
        expect(I("timer-label")).to_have_text("1 min")
        a = I("timer-left").inner_text(); isl.wait_for_timeout(1300); b = I("timer-left").inner_text()
        assert a in ("1:00", "0:59") and b != a, (a, b)
        assert I("view-status").count() == 0, "the widget's own status line would repeat it"
    check("a running countdown shows its name and the time left, ticking", shows)

    def media_chip():
        H("setSession({title:'Song',artist:'A',playing:true,canPause:true})")
        expect(I("view-media")).to_be_visible(timeout=3000)
        expect(I("timer-chip")).to_have_text(__import__("re").compile(r"^0:\d\d$"))
        assert I("status-dot").count() == 0
        H("setSession(null)")
        expect(I("view-timer")).to_be_visible(timeout=3000)
    check("with music playing the time left sits at the end of the music pill", media_chip)

    def setting_off():
        H("patchSettings({island:{showWidgetStatus:false}})")
        expect(I("view-timer")).to_have_count(0, timeout=3000)
        H("patchSettings({island:{showWidgetStatus:true}})")
        expect(I("view-timer")).to_be_visible(timeout=3000)
    check("turning the setting off removes the timer; on brings it back", setting_off)

    def survives_the_hub():
        hub.goto("about:blank")
        isl.evaluate("()=>window.__harness.hub.api.hubSetStatus('countdown', null)")  # what the native side does when the window goes
        isl.wait_for_timeout(300)
        expect(I("view-timer")).to_be_visible()
    check("closing the Hub does not take the timer off the island", survives_the_hub)

    def done():
        H("hub.expire()")
        expect(I("view-timerDone")).to_be_visible(timeout=3000)
        expect(I("view-timerDone")).to_contain_text("Time’s up")
        I("island").click()
        expect(I("tab-widgets")).to_have_attribute("aria-selected", "true")
        expect(I("island-timer")).to_have_attribute("data-state", "finished")
        isl.keyboard.press("Escape"); isl.mouse.move(5, 700)
        expect(I("view-idle")).to_be_visible(timeout=3000)
    check("when it ends the island says so; opening it lands on the timers and settles the alert", done)

    def old_news():
        H("hub.reset()")
        isl.evaluate("()=>window.__harness.hub.api.countdownStart('Old', 600000).then(id => window.__harness.hub.expire(id, 3600000))")
        isl.wait_for_timeout(500)
        assert I("view-timerDone").count() == 0
    check("a timer that ended long ago (PC asleep) is not announced", old_news)

    def controls():
        H("hub.reset()"); I("island").click(); I("tab-widgets").click()
        isl.locator('[data-testid="quick-timer"][data-minutes="5"]').click()
        expect(I("island-timer")).to_have_attribute("data-state", "running")
        I("timer-pause").click(); expect(I("island-timer")).to_have_attribute("data-state", "paused")
        I("timer-resume").click(); expect(I("island-timer")).to_have_attribute("data-state", "running")
        I("timer-remove").click(); expect(I("island-timer")).to_have_count(0)
    check("the Widgets tab starts, pauses, resumes and cancels a countdown", controls)

    def pomodoro_keeps_its_rules():
        isl.evaluate("()=>window.__harness.hub.api.timerCreate('pomodoro','Focus',1500000).then(id=>window.__harness.hub.api.timerStart(id))")
        expect(I("timer-pause")).to_be_visible()
        assert I("timer-remove").count() == 0
        H("hub.reset()")
    check("a Pomodoro can be paused but not deleted from the island", pomodoro_keeps_its_rules)

    check("no console errors", lambda: (_ for _ in ()).throw(AssertionError(errors[:3])) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

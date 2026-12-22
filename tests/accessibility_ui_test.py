"""Accessibility (redesign stage 10): axe-core finds no serious or critical violations on any surface, in Dark and
Daylight: every Settings page, the Widgets Hub, VEX Connect, the Quick Launcher (empty and with results), Lens, each island
tab and the screenshot editor (60 surfaces). Also checks that the seek slider reports its value.
Run against `npm run dev` (test backend); axe-core is a dev dependency."""
import json
import os
import sys
from playwright.sync_api import sync_playwright

AXE = os.path.join(os.path.dirname(__file__), "..", "node_modules", "axe-core", "axe.min.js")
BASE = "http://localhost:1420"
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:1500])


def seed(s): return f"try{{if(!sessionStorage.getItem('seeded')){{localStorage.setItem('islet-test-settings', {json.dumps(json.dumps(s))});sessionStorage.setItem('seeded','1')}}}}catch(e){{}}"


out = {}


def run(pg, name):
    pg.add_script_tag(path=AXE)
    out[name] = pg.evaluate("""async () => { const r = await axe.run(document, {resultTypes:['violations']});
      return r.violations.filter(v => v.impact === 'serious' || v.impact === 'critical').map(v => ({id:v.id, impact:v.impact, nodes:v.nodes.slice(0,3).map(n=>n.target.join(' ')+' :: '+(n.failureSummary||'').split('\\n').slice(0,2).join(' '))})); }""")


with sync_playwright() as p:
    b = p.chromium.launch()
    for theme in ("dark", "light"):
        settings = {"appearance": {"theme": theme}, "clipboard": {"enabled": True}, "notifications": {"enabled": True}, "connect": {"enabled": True}, "ai": {"models": {"ollama": "llama3.2:latest"}}}
        # settings pages
        ctx = b.new_context(viewport={"width": 1000, "height": 700}); ctx.add_init_script(seed(settings)); pg = ctx.new_page()
        pg.goto(BASE + "/settings.html"); pg.wait_for_selector('[data-testid="settings"]')
        for page in ["appearance", "island", "music", "assistant", "notifications", "clipboard", "screenshot", "lens", "launcher", "routines", "connect", "general", "data", "developer", "about"]:
            pg.locator(f'[data-testid="page-{page}"]').click(); pg.wait_for_timeout(250); run(pg, f"{theme}/settings/{page}")
            if page == "routines":
                pg.locator('[data-testid="rt-new"]').click()
                for v in ("openApp", "openPath", "openLink", "timer", "volume", "message"): pg.locator('[data-testid="rt-add"]').select_option(v)
                pg.locator('[data-testid="rt-trigger"]').select_option("appOpened"); pg.locator('[data-testid="rt-hours"]').click(); pg.wait_for_timeout(300)
                run(pg, f"{theme}/settings/routines-edit")
        for url, sel, name in [("/hub.html", '[data-testid="hub"]', "hub"), ("/connect.html", '[data-testid="cx-root"]', "connect"), ("/launcher.html", '[data-testid="launcher"]', "launcher")]:
            pg.goto(BASE + url); pg.wait_for_selector(sel); pg.wait_for_timeout(600)
            if name == "launcher":
                pg.evaluate("()=>{window.__harness.launcher.reset();window.__harness.launcher.emitOpen();}"); pg.wait_for_timeout(300)
                run(pg, f"{theme}/launcher/empty"); pg.locator('[data-testid="lx-input"]').type("co", delay=5); pg.wait_for_timeout(500)
            run(pg, f"{theme}/{name}")
        pg.goto(BASE + "/welcome.html"); pg.wait_for_selector('[data-testid="welcome"]'); pg.wait_for_timeout(2700); run(pg, f"{theme}/welcome/0")
        for i in range(1, 5): pg.locator('[data-testid="wl-next"]').click(); pg.wait_for_timeout(500); run(pg, f"{theme}/welcome/{i}")
        # Lens: with an answer, then a QR code and the question whether the picture may be sent
        pg.goto(BASE + "/lens.html"); pg.wait_for_selector('[data-testid="lens-text"]')
        pg.locator('[data-testid="lens-identify"]').click(); pg.wait_for_selector('[data-testid="lens-answer"]'); pg.wait_for_timeout(400); run(pg, f"{theme}/lens/answer")
        pg.evaluate("()=>{const L=window.__harness.lens; L.setInfo({provider:'OpenAI',local:false}); L.show({found:{codes:[{type:'link',url:'https://example.com/a'}]}})}")
        pg.wait_for_selector('[data-testid="lens-code"]'); pg.wait_for_timeout(200); pg.locator('[data-testid="lens-explain"]').click(); pg.wait_for_selector('[data-testid="lens-consent"]'); pg.wait_for_timeout(400); run(pg, f"{theme}/lens/consent")
        # island tabs
        pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
        pg.evaluate("window.__harness.setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:62000, status:'playing'})")
        pg.evaluate("window.__harness.clipboardCopyExternal({kind:'text', text:'hello'})")
        isl = pg.locator('[data-testid="island"]'); isl.hover(); pg.wait_for_timeout(900)
        if isl.get_attribute("data-expanded") != "true": pg.evaluate("window.__harness.emitIslandToggle()"); pg.wait_for_timeout(900)
        for tab in ("music", "lyrics", "assistant", "notifications", "clipboard", "screenshot", "widgets"):
            t = pg.locator(f'[data-testid="tab-{tab}"]')
            if t.count(): t.click(); pg.wait_for_timeout(400); run(pg, f"{theme}/island/{tab}")
            if tab == "clipboard":
                pg.locator('[data-testid="clip-useas-open"]').first.focus(); pg.keyboard.press("Enter")
                pg.wait_for_selector('[data-testid="useas-preview"]'); pg.wait_for_timeout(400); run(pg, f"{theme}/island/clipboard-use-as")
            if tab == "music":
                bar = pg.locator('[data-testid="progress-bar"]')
                vt = bar.get_attribute("aria-valuetext") or ""
                check(f"{theme}: the seek slider reports its value", lambda bar=bar, vt=vt: None if bar.get_attribute("aria-valuenow") is not None and " of " in vt else (_ for _ in ()).throw(AssertionError(vt)))
        # editor
        sid = pg.evaluate("([w,h]) => window.__harness.addShot({w,h})", [640, 400])
        ep = ctx.new_page(); ep.goto(f"{BASE}/editor.html?id={sid}"); ep.wait_for_selector('[data-testid="editor-canvas"]'); ep.wait_for_timeout(500); run(ep, f"{theme}/editor")
        ctx.close()
    b.close()

for name in sorted(out):
    check(f"{name}: no serious or critical accessibility violations", lambda name=name: (_ for _ in ()).throw(AssertionError(json.dumps(out[name]))) if out[name] else None)
check("audited every surface", lambda: None if len(out) == 72 else (_ for _ in ()).throw(AssertionError(len(out))))
print(f"{sum(results)}/{len(results)} accessibility checks passed")
sys.exit(0 if all(results) else 1)

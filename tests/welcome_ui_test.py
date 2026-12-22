"""The introduction: five steps, every choice is a real setting, works with the keyboard and without motion. Run against
`npm run dev` (test backend)."""
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []

def check(name, fn):
    try: fn(); results.append(True); print("PASS", name)
    except Exception as e: results.append(False); print("FAIL", name, "->", str(e)[:500])

with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 760, "height": 600}, reduced_motion="reduce")
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    def load():
        pg.goto(BASE + "/welcome.html"); pg.wait_for_selector('[data-testid="welcome"]')
    load()
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    H = lambda js: pg.evaluate("()=>window.__harness." + js)
    def step(n): expect(T("welcome")).to_have_attribute("data-step", str(n))

    def fits():
        for i in range(5):
            step(i)
            over = pg.evaluate("() => { const e = document.querySelector('.wl-body'); return [e.scrollHeight - e.clientHeight, e.scrollWidth - e.clientWidth]; }")
            assert max(over) <= 1, f"step {i} does not fit: {over}"
            if i < 4: T("wl-next").click()
        for i in range(4, 0, -1): T("wl-back").click()
        step(0)
    check("every step fits in the window, and one can go back", fits)

    def choices():
        T("wl-next").click(); step(1)
        T("preset-aurora").click()
        expect(T("preset-aurora")).to_have_attribute("aria-pressed", "true")
        T("visibility-auto").click()
        T("wl-next").click(); step(2)
        T("wl-notifications").click(); T("wl-clipboard").click(); T("wl-lyrics").click(); T("wl-startup").click()
        expect(T("wl-startup")).to_have_attribute("aria-checked", "true")
        s = pg.evaluate("async () => window.__harness.settings ?? JSON.parse(localStorage.getItem(Object.keys(localStorage).find(k => k.includes('settings'))))")
        assert s["appearance"]["customAccent"] == "#5eead4" and s["island"]["visibility"] == "auto"
        assert s["notifications"]["enabled"] and s["clipboard"]["enabled"] and s["music"]["lyricsOnline"] is False
        assert H("startup") == "on"
    check("what is chosen is set at once", choices)

    def ollama():
        T("wl-next").click(); step(3)
        expect(T("wl-ai-none")).to_have_attribute("aria-checked", "true")
        T("wl-ai-local").click()
        expect(T("wl-ollama")).to_contain_text("Ollama is ready")
        assert T("wl-model").input_value()
    check("Ollama is looked for only when chosen, and a model can be picked", ollama)

    def own_key():
        T("wl-ai-key").click(); T("wl-next").click(); step(4)
        T("wl-next").click(); pg.wait_for_timeout(50)
        assert H("data.calls")[-1] == {"do": "welcomeDone", "page": "assistant"}
    check("with a key, it goes on to the Assistant settings", own_key)

    def shortcuts():
        T("wl-key-lens").click(); pg.keyboard.press("Control+Shift+L")
        expect(T("wl-key-lens")).to_have_text("Ctrl+Shift+L")
        H("data.setNotices([{id: 'shortcut-0', text: 'Another app is using Alt+Space.'}, {id: 'damaged-a', text: 'A file'}])")
        expect(T("wl-problem")).to_have_count(1)
    check("a shortcut can be changed here, and a taken one is told", shortcuts)

    def keyboard():
        load()
        pg.keyboard.press("Tab"); pg.keyboard.press("Tab"); pg.keyboard.press("Enter"); step(1)
        assert pg.evaluate("() => document.activeElement.tagName") == "H1", "a new step is read from its title"
        load(); T("wl-skip").click(); pg.wait_for_timeout(50)
        assert H("data.calls")[-1] == {"do": "welcomeDone", "page": None}
    check("works with the keyboard; Skip closes it", keyboard)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"\n{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

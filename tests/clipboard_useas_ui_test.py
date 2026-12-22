"""Clipboard "Use as": a copied text in another form, made locally, and the opt-in AI actions, which send nothing until
Send is pressed. Run against `npm run dev` (test backend)."""
import json
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


def seed(settings):
    return f"try{{localStorage.setItem('islet-test-settings', {json.dumps(json.dumps(settings))})}}catch(e){{}}"


with sync_playwright() as p:
    b = p.chromium.launch()
    errors = []

    def island(clip):
        ctx = b.new_context(viewport={"width": 900, "height": 520})
        ctx.add_init_script(seed({"clipboard": {"enabled": True, **clip}}))
        pg = ctx.new_page()
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.goto(BASE + "/"); pg.wait_for_function("window.__harness")
        for t in ["https://a.io/x and\nhttps://b.io/y", '{"name":"VEX","ok":true}', "Hello there"]:
            pg.evaluate("t=>window.__harness.clipboardCopyExternal({kind:'text', text:t})", t)
        pg.evaluate("window.__harness.clipboardCopyExternal({kind:'image'})")
        pg.locator('[data-testid="island"]').click()
        pg.locator('[data-testid="tab-clipboard"]').click()
        expect(pg.locator('[data-testid="clip-item"]')).to_have_count(4)
        return pg

    t = lambda pg, i: pg.locator(f'[data-testid="{i}"]')
    row = lambda pg, text: t(pg, "clip-item").filter(has_text=text)
    writes = lambda pg: [w["text"] for w in pg.evaluate("window.__harness.clipboardWrites")]

    def open_(pg, text):
        r = row(pg, text); r.hover(); t(r, "clip-useas-open").click()
        expect(t(pg, "clip-useas")).to_be_visible()

    pg = island({})

    def previews_and_copies():
        open_(pg, '"name"')
        expect(t(pg, "useas-jsonPretty")).to_have_attribute("aria-pressed", "true")
        expect(t(pg, "useas-preview")).to_contain_text('"name": "VEX"')
        t(pg, "useas-upper").click()
        expect(t(pg, "useas-preview")).to_contain_text('{"NAME"')
        t(pg, "useas-copy").click()
        expect(t(pg, "clipboard-panel")).to_be_visible()
        assert writes(pg) == ['{"NAME":"VEX","OK":TRUE}'], writes(pg)
        expect(row(pg, '"name"')).to_contain_text("Copied")
    check("a form is previewed, and copying it goes back to the list", previews_and_copies)

    def only_what_applies():
        open_(pg, "Hello there")
        assert t(pg, "useas-jsonPretty").count() == 0 and t(pg, "useas-links").count() == 0
        assert pg.get_by_text("Summarise").count() == 0, "no AI until it is switched on"
        t(pg, "useas-back").click()
        img = t(pg, "clip-item").first
        assert img.get_attribute("data-kind") == "image" and t(img, "clip-useas-open").count() == 0, "images have no text forms"
    check("only forms that change the text are offered, and no AI by default", only_what_applies)

    def keyboard():
        open_(pg, "a.io")
        expect(t(pg, "useas-links")).to_be_focused()
        pg.keyboard.press("ArrowDown")
        expect(t(pg, "useas-oneLine")).to_have_attribute("aria-pressed", "true")
        expect(t(pg, "useas-preview")).to_have_text("https://a.io/x and https://b.io/y")
        pg.keyboard.press("Escape")
        expect(t(pg, "clipboard-panel")).to_be_visible()
    check("arrow keys choose a form and Escape goes back to the list, not out of the island", keyboard)

    def failure_is_shown():
        open_(pg, "Hello there")
        pg.evaluate("window.__harness.failNextClipboardCopy('The clipboard is in use.')")
        t(pg, "useas-copy").click()
        expect(t(pg, "useas-error")).to_have_text("The clipboard is in use.")
        t(pg, "useas-back").click()
    check("a failed copy says why and stays open", failure_is_shown)

    ai = island({"ai": True})
    sends = lambda: ai.evaluate("window.__harness.clipboardAiSends")

    def ai_asks_first():
        open_(ai, "Hello there")
        t(ai, "useas-ai-translate").click()
        expect(t(ai, "useas-disclosure")).to_contain_text("Ollama (qwen3.5:2b)")
        ai.wait_for_timeout(200)
        assert sends() == [], "choosing an AI action must not send anything"
        t(ai, "useas-language").select_option("French")
        t(ai, "useas-send").click()
        expect(t(ai, "useas-answer")).to_have_attribute("data-state", "done")
        s = sends(); assert len(s) == 1 and s[0]["kind"] == "translate" and s[0]["language"] == "French", s
        expect(t(ai, "useas-answer")).to_contain_text("A short answer.")
        t(ai, "useas-copy").click()
        assert writes(ai) == ["A short answer."], writes(ai)
    check("AI: names the provider, sends only on Send, and the answer can be copied", ai_asks_first)

    def ai_error_and_stop():
        open_(ai, "Hello there")
        t(ai, "useas-ai-summarize").click()
        ai.evaluate("window.__harness.launcher.setAiScript({chunks:[], error:'Ollama is not running.', delayMs:10})")
        t(ai, "useas-send").click()
        expect(t(ai, "useas-answer")).to_contain_text("Ollama is not running.")
        ai.evaluate("window.__harness.launcher.setAiScript({chunks:['one ','two ','three '], delayMs:400})")
        t(ai, "useas-send").click()
        expect(t(ai, "useas-answer")).to_contain_text("one")
        t(ai, "useas-stop").click()
        ai.wait_for_timeout(1400)
        expect(t(ai, "useas-disclosure")).to_be_visible()
        t(ai, "useas-back").click()
    check("AI: an error is shown with a way to retry, and Stop discards the late answer", ai_error_and_stop)

    def ai_not_ready():
        ai.evaluate("window.__harness.launcher.setAiInfo({provider:'OpenAI', model:'', ready:false, problem:'No model is chosen. Pick one in Settings > Assistant.'})")
        open_(ai, "Hello there")
        t(ai, "useas-ai-explain").click()
        expect(t(ai, "useas-disclosure")).to_contain_text("No model is chosen")
        expect(t(ai, "useas-send")).to_be_disabled()
        t(ai, "useas-back").click()
    check("AI: says what is missing when no provider is ready", ai_not_ready)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"\n{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

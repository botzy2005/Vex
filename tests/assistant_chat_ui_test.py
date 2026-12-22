"""AI Assistant chat (redesign stage 7): a provider picker in the header, a composer that grows with its text (Enter
sends, Shift+Enter adds a line), no voice button, one error at a time, a copy button on answers, the music-sharing row
only when there is music, and everything inside the fixed island. Run against `npm run dev` (test backend)."""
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
    return f"try{{if(!sessionStorage.getItem('seeded')){{localStorage.setItem('islet-test-settings', {json.dumps(json.dumps(settings))});sessionStorage.setItem('seeded','1')}}}}catch(e){{}}"


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 900, "height": 520}, permissions=["clipboard-read", "clipboard-write"])
    ctx.add_init_script(seed({"ai": {"provider": "ollama", "models": {"ollama": "llama3.2:latest"}}}))
    pg = ctx.new_page()
    errors = []
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/index.html"); pg.wait_for_selector('[data-testid="island"]')
    isl = pg.locator('[data-testid="island"]')
    T = lambda t: pg.locator(f'[data-testid="{t}"]')
    H = lambda js: pg.evaluate("window.__harness." + js)

    def expand():
        isl.hover(); pg.wait_for_timeout(900)
        if isl.get_attribute("data-expanded") != "true":
            H("emitIslandToggle()"); pg.wait_for_timeout(900)

    def goto_assistant():
        expand(); T("tab-assistant").click(); pg.wait_for_timeout(350)

    def composer(): return T("assistant-input")

    def say(msg):
        composer().click(); composer().fill(msg); pg.keyboard.press("Enter")

    goto_assistant()

    def no_voice_button():
        panel = T("assistant-panel")
        assert panel.locator('[aria-label*="Voice" i]').count() == 0, "a voice button is shown"
        assert composer().evaluate("e=>e.tagName") == "TEXTAREA"
    check("the composer has no voice button and takes more than one line", no_voice_button)

    def composer_grows():
        h1 = composer().bounding_box()["height"]
        composer().click(); composer().fill("")
        pg.keyboard.type("first line"); pg.keyboard.press("Shift+Enter"); pg.keyboard.type("second line")
        assert composer().input_value() == "first line\nsecond line", repr(composer().input_value())
        assert len(H("aiSends") or []) == 0, "Shift+Enter must not send"
        pg.wait_for_timeout(100)
        h2 = composer().bounding_box()["height"]
        assert h2 > h1 + 10, (h1, h2)
        composer().fill("\n".join(f"line {i}" for i in range(12))); pg.wait_for_timeout(100)
        h3 = composer().bounding_box()["height"]
        assert h3 <= h1 * 3.2, f"composer grew to {h3}px (one line is {h1}px)"
        assert composer().get_attribute("data-scrolls") == "true"
        composer().fill(""); pg.wait_for_timeout(100)
        assert abs(composer().bounding_box()["height"] - h1) < 1
    check("the composer grows with its text up to a limit, and Shift+Enter adds a line", composer_grows)

    def enter_sends():
        H("setAiScript({chunks:['Hello **there**'], delayMs:40})")
        say("multi\nline?"); pg.wait_for_timeout(700)
        assert H("aiSends")[-1]["text"] == "multi\nline?", H("aiSends")[-1]
        expect(T("msg-user").last).to_contain_text("multi")
        assert composer().input_value() == ""
        expect(T("msg-assistant").last).to_contain_text("Hello there")
    check("Enter sends the message and clears the composer", enter_sends)

    def copy_answer():
        msg = T("msg-assistant").last
        btn = msg.locator('[data-testid="copy-msg"]')
        assert btn.count() == 1
        assert T("msg-user").last.locator('[data-testid="copy-msg"]').count() == 0, "your own messages have no copy button"
        msg.hover(); pg.wait_for_timeout(250)
        assert float(btn.evaluate("e=>getComputedStyle(e).opacity")) > 0.9
        btn.click(); pg.wait_for_timeout(200)
        assert pg.evaluate("navigator.clipboard.readText()") == "Hello **there**"
        expect(btn).to_have_attribute("aria-label", "Copied")
    check("answers have a copy button that copies the reply's text", copy_answer)

    def answer_again():
        n = T("msg-user").count()
        expect(T("again")).to_have_count(1)
        H("setAiScript({chunks:['A better ', 'answer'], delayMs:150})")
        T("msg-assistant").last.hover(); T("again").click()
        expect(T("msg-assistant").filter(has_text="Hello there")).to_have_count(0)
        expect(T("msg-assistant").last).to_contain_text("A better answer")
        assert T("msg-user").count() == n, "the question is not repeated"
        assert H("aiSends")[-1]["text"] == "multi\nline?"
    check("an answer can be asked for again and the new one takes its place", answer_again)

    def try_again():
        H("setAiScript({chunks:[], error:{message:'The network is down.', kind:'network'}})")
        say("are you there?")
        expect(T("chat-error")).to_contain_text("network is down")
        H("setAiScript({chunks:['Yes'], delayMs:20})")
        T("try-again").click()
        expect(T("msg-assistant").last).to_contain_text("Yes")
        expect(T("chat-error")).to_have_count(0)
        expect(T("msg-user").filter(has_text="are you there?")).to_have_count(1)
    check("after an error the same message can be sent again with one click", try_again)

    def find_chat():
        for w in ("apples", "pears", "plums", "figs", "dates"):
            T("btn-new-chat").click(); say(f"about {w}"); expect(T("again")).to_have_count(1)
        T("btn-history").click()
        assert T("history-item").count() >= 6
        T("history-find").fill("PLUM")
        expect(T("history-item")).to_have_count(1)
        T("history-find").fill("zzz")
        expect(T("history-none")).to_be_visible()
        T("history-find").fill("plum"); T("history-item").click()
        expect(T("chat-title")).to_have_text("about plums")
    check("a long history can be searched", find_chat)

    def provider_picker():
        chip = T("model-chip")
        expect(chip).to_contain_text("Ollama"); expect(chip).to_contain_text("llama3.2:latest")
        chip.click(); pg.wait_for_timeout(200)
        menu = T("provider-menu")
        expect(menu).to_be_visible()
        opts = menu.locator('[data-testid="provider-option"]')
        assert opts.count() == 6, opts.count()
        cur = menu.locator('[data-provider="ollama"]')
        assert cur.get_attribute("aria-checked") == "true"
        expect(menu.locator('[data-provider="openai"]')).to_contain_text("no model")
        bb, ib = menu.bounding_box(), isl.bounding_box()
        assert bb["x"] >= ib["x"] - 0.5 and bb["x"] + bb["width"] <= ib["x"] + ib["width"] + 0.5 and bb["y"] + bb["height"] <= ib["y"] + ib["height"] + 0.5, (bb, ib)
        hidden = menu.locator('[role^="menuitem"]').evaluate_all("""els => els.filter(e => { const r = e.getBoundingClientRect();
            const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); return !hit || !e.contains(hit); }).map(e => e.textContent)""")
        assert not hidden, f"menu items are covered or clipped: {hidden}"
        pg.keyboard.press("Escape"); pg.wait_for_timeout(250)
        expect(menu).to_have_count(0)
        assert isl.get_attribute("data-expanded") == "true", "Escape in the menu must not collapse the island"
        chip.click(); pg.wait_for_timeout(200)
        T("provider-menu").locator('[data-provider="openai"]').click(); pg.wait_for_timeout(400)
        expect(chip).to_contain_text("OpenAI"); expect(chip).to_contain_text("choose a model")
        chip.click(); pg.wait_for_timeout(200)
        T("provider-menu").locator('[data-provider="ollama"]').click(); pg.wait_for_timeout(400)
        expect(chip).to_contain_text("llama3.2:latest")
        chip.click(); pg.wait_for_timeout(200)
        before = H("settingsOpened")
        T("provider-settings").click(); pg.wait_for_timeout(200)
        expect(T("provider-menu")).to_have_count(0)
        assert H("settingsOpened") == before + 1
    check("the header picker switches provider in place and links to Settings", provider_picker)

    def picker_locked_while_answering():
        H("setAiScript({chunks:['a ','b ','c ','d'], delayMs:400})")
        say("slow one"); pg.wait_for_timeout(300)
        expect(T("model-chip")).to_be_disabled()
        pg.wait_for_timeout(2200)
        expect(T("model-chip")).to_be_enabled()
    check("the provider can't be switched while an answer is streaming", picker_locked_while_answering)

    def one_error():
        T("btn-new-chat").click(); pg.wait_for_timeout(250)
        H("patchSettings({ai:{provider:'openai'}})"); pg.wait_for_timeout(300)
        H("emitAssistant('error')")
        say("hello"); pg.wait_for_timeout(500)
        expect(T("chat-error")).to_have_count(1)
        expect(T("setup-hint")).to_have_count(0)
        st = T("assistant-status")
        assert st.get_attribute("data-state") != "error", "the face's error line repeats the chat error"
        alerts = pg.locator('[data-testid="assistant-panel"] [role="alert"]').count()
        assert alerts == 1, alerts
        T("chat-error").locator("text=Dismiss").click(); pg.wait_for_timeout(250)
        expect(T("setup-hint")).to_be_visible()
        composer().fill("")
        H("patchSettings({ai:{provider:'ollama'}})"); H("emitAssistant('idle')"); pg.wait_for_timeout(300)
    check("one error at a time: the chat error replaces the setup hint and the face's error line", one_error)

    def music_row_only_with_music():
        H("setSession(null)"); pg.wait_for_timeout(300)
        expect(pg.locator(".attach-row")).to_have_count(0)
        H("setSession({title:'Night Drive', artist:'The Testers', durationMs:200000, positionMs:62000, status:'playing'})"); pg.wait_for_timeout(400)
        expect(pg.locator(".attach-row")).to_have_count(1)
        expect(pg.locator(".attach-note")).to_contain_text("only when you ask")
        H("setSession(null)"); pg.wait_for_timeout(300)
    check("the music-sharing row (and its privacy note) appears only when music is playing", music_row_only_with_music)

    def fits_island():
        H("setAiScript({chunks:['```\\n" + "x" * 300 + "\\n```\\n\\n" + "word " * 120 + "'], delayMs:30})")
        say("long"); pg.wait_for_timeout(900)
        out = pg.evaluate("""() => { const i = document.querySelector('[data-testid=island]').getBoundingClientRect(); const bad = [];
          for (const el of document.querySelectorAll('[data-testid=assistant-panel] *')) { if (el.closest('.chat-scroll')) continue;
            const r = el.getBoundingClientRect(); if (!r.width || !r.height) continue;
            if (r.left < i.left - 0.5 || r.right > i.right + 0.5 || r.top < i.top - 0.5 || r.bottom > i.bottom + 0.5) bad.push(String(el.className)); }
          const s = document.querySelector('.chat-scroll'); const sr = s.getBoundingClientRect();
          if (sr.bottom > i.bottom + 0.5 || s.scrollWidth > s.clientWidth + 1) bad.push('chat-scroll');
          return bad; }""")
        assert not out, out
    check("long answers and code stay inside the island (the chat scrolls, nothing spills sideways)", fits_island)

    def light_theme_contrast():
        H("patchSettings({appearance:{theme:'light'}})"); pg.wait_for_timeout(400)
        u = T("msg-user").last.locator(".bubble")
        fg, bg = u.evaluate("e=>[getComputedStyle(e).color, getComputedStyle(e).backgroundColor]")
        assert fg != bg, (fg, bg)
        H("patchSettings({appearance:{theme:'dark'}})"); pg.wait_for_timeout(300)
    check("chat colours hold up in the Daylight theme", light_theme_contrast)

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} assistant chat checks passed")
sys.exit(0 if all(results) else 1)

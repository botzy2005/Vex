"""Browser tests for VEX Lens: the window (text, QR codes, questions, permission, web search), the selection layer, its
settings and its entry points on the island, run against `npm run dev` with the in-browser test backend. Capturing the
screen and Windows' text recognition are not exercised here."""
import json, sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


with sync_playwright() as p:
    b = p.chromium.launch()
    ctx = b.new_context(viewport={"width": 460, "height": 700}, permissions=["clipboard-read", "clipboard-write"])
    errors = []

    def watch(pg):
        pg.on("pageerror", lambda e: errors.append(str(e)))
        pg.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
        return pg

    pg = watch(ctx.new_page())
    pg.goto(BASE + "/lens.html"); pg.wait_for_selector('[data-testid="lens"]')
    T = lambda i: pg.locator(f'[data-testid="{i}"]')
    J = lambda js, a=None: pg.evaluate(js, a)
    calls = lambda: J("window.__harness.lens.calls")
    asks = lambda: J("window.__harness.lens.asks")
    clip = lambda: J("navigator.clipboard.readText()")
    stored = lambda: json.loads(J("localStorage.getItem('islet-test-settings')") or "{}").get("lens", {})
    show = lambda found: (J("f => window.__harness.lens.show({found: f})", found), pg.wait_for_timeout(200))

    def text():
        expect(T("lens-text")).to_contain_text("Geöffnet Dienstag")
        T("lens-copy-text").click(); expect(T("lens-note")).to_have_text("Text copied")
        assert clip().startswith("Bahnhof Museum\nGeöffnet"), clip()
        # with a part selected, only that part is used, and the click keeps the selection
        J("""() => { const n = document.querySelector('[data-testid=lens-text]').firstChild; const r = document.createRange(); r.setStart(n, 0); r.setEnd(n, 7); const s = getSelection(); s.removeAllRanges(); s.addRange(r); }""")
        T("lens-copy-text").click(); pg.wait_for_timeout(100)
        assert clip() == "Bahnhof", clip()
        T("lens-search-text").click(); pg.wait_for_timeout(100)
        assert calls()[-1] == {"do": "search", "arg": "Bahnhof"}, calls()
        J("getSelection().removeAllRanges()")
        T("lens-link").click(); pg.wait_for_timeout(100)
        assert calls()[-1] == {"do": "open", "arg": "https://www.bahnhof-museum.example.de"}, calls()
    check("text can be copied, partly copied, searched, and its links opened", text)

    def nothing_sent_by_itself():
        assert asks() == [] and not any(c["do"] == "web" for c in calls()), (asks(), calls())
    check("opening Lens asks no AI and no web service by itself", nothing_sent_by_itself)

    def on_picture():
        bx = T("lens-canvas").bounding_box()
        def drag(a, z):
            pg.mouse.move(bx["x"] + bx["width"] * a[0], bx["y"] + bx["height"] * a[1]); pg.mouse.down()
            pg.mouse.move(bx["x"] + bx["width"] * z[0], bx["y"] + bx["height"] * z[1], steps=4); pg.mouse.up(); pg.wait_for_timeout(60)
        drag((.1, .43), (.1, .43)); T("pick-copy").click(); pg.wait_for_timeout(80); assert clip() == "Geöffnet", clip()
        drag((.1, .43), (.1, .43)); T("pick-copy").click(); pg.wait_for_timeout(80)  # the same word again: its line
        assert clip() == "Geöffnet Dienstag bis Sonntag, 10 bis 18 Uhr.", clip()
        drag((.1, .43), (.16, .54)); expect(T("lens-picked")).to_have_count(2)
        T("pick-copy").click(); pg.wait_for_timeout(80); assert clip() == "Geöffnet Dienstag bis Sonntag, 10 bis 18 Uhr.\nFührungen", clip()
        T("pick-search").click(); T("pick-note").click(); pg.wait_for_timeout(80)
        assert calls()[-1]["do"] == "search" and calls()[-1]["arg"].endswith("Führungen"), calls()
        assert J("window.__harness.hub.data('notes')")["notes"][0]["body"].endswith("\nFührungen")
        pg.keyboard.press("Escape"); expect(T("lens-picked")).to_have_count(0); assert calls()[-1]["do"] == "search", "Escape dropped the selection, not the window"
        pg.keyboard.press("Control+a"); expect(T("lens-picked")).to_have_count(4); pg.keyboard.press("Control+c"); pg.wait_for_timeout(80); assert clip().startswith("Bahnhof Museum\n"), clip()
        pg.keyboard.press("Escape")
        # beside the text a part can be drawn, looked at alone, and left again
        drag((.6, .05), (.95, .25)); expect(T("lens-area")).to_be_visible(); T("lens-focus").click()
        expect(T("lens-whole")).to_be_visible(); c = calls()[-1]; assert c["do"] == "focus" and all(abs(float(v) - w) < .02 for v, w in zip(c["arg"].split(), (.6, .05, .35, .2))), c
        T("lens-whole").click(); expect(T("lens-whole")).to_have_count(0); expect(T("lens-area")).to_have_count(0)
        assert asks() == []
    check("on the picture: words and lines are selected, copied, searched and noted, and a part is looked at alone", on_picture)

    def identify():
        T("lens-identify").click()
        expect(T("lens-question")).to_have_text("What is this?")
        expect(T("lens-answer")).to_contain_text("open Tuesday to Sunday")
        assert "SEARCH" not in T("lens-answer").inner_text().upper().replace("SEARCH “", ""), T("lens-answer").inner_text()
        T("lens-search-answer").click(); pg.wait_for_timeout(100)
        assert calls()[-1] == {"do": "search", "arg": "Bahnhof Museum opening hours"}
        T("lens-copy-answer").click(); pg.wait_for_timeout(100)
        assert clip() == "A sign for the **Bahnhof Museum**, open Tuesday to Sunday.", clip()
        expect(T("lens-where")).to_contain_text("on this PC")
        expect(T("lens-text")).to_have_count(0); T("lens-text-toggle").click(); expect(T("lens-text")).to_be_visible()  # folded while talking
        T("lens-answer-again").click(); pg.wait_for_timeout(300)
        expect(T("lens-answer")).to_have_count(1); expect(T("lens-question")).to_have_count(1); assert calls()[-1] == {"do": "again"}
        T("lens-follow").first.click(); pg.wait_for_timeout(300)
        assert asks()[-1]["task"] == {"type": "ask", "question": "Make that shorter."}; expect(T("lens-answer")).to_have_count(2)
    check("an object is identified, with a web search for it, another answer and a follow-up", identify)

    def only_the_marked_text():
        T("lens-canvas").scroll_into_view_if_needed(); bx = T("lens-canvas").bounding_box()
        pg.mouse.click(bx["x"] + bx["width"] * .1, bx["y"] + bx["height"] * .43)
        n = len(asks()); T("pick-translate").click(); pg.wait_for_timeout(250); T("pick-explain").click(); pg.wait_for_timeout(250)
        assert [a["task"] for a in asks()[n:]] == [{"type": "translate", "language": "English", "text": "Geöffnet"}, {"type": "ask", "question": "What does “Geöffnet” mean here?"}], asks()[n:]
        pg.keyboard.press("Escape"); J("window.__harness.lens.show({found:{text:'Hello'}})"); pg.wait_for_timeout(200)
        T("lens-explain").click(); expect(T("lens-answer")).to_have_count(1)
    check("only the marked words are translated or explained", only_the_marked_text)

    def follow_up():
        n = T("lens-answer").count(); J("window.__harness.lens.setScript({chunks:['Ten to ','six.']})")
        T("lens-input").fill("When is it open?"); T("lens-input").press("Enter")
        expect(T("lens-answer")).to_have_count(n + 1); expect(T("lens-answer").last).to_contain_text("Ten to six.")
        assert asks()[-1]["task"] == {"type": "ask", "question": "When is it open?"} and T("lens-input").input_value() == ""
        T("lens-keep").click(); pg.wait_for_timeout(100)
        assert calls()[-1] == {"do": "keep"}
    check("further questions, and going on in the assistant", follow_up)

    def translate():
        T("lens-language").select_option("Spanish"); pg.wait_for_timeout(150)
        assert stored()["translateTo"] == "Spanish"
        T("lens-translate").click(); pg.wait_for_timeout(300)
        assert asks()[-1]["task"] == {"type": "translate", "language": "Spanish"}
        expect(T("lens-question").last).to_contain_text("Only the text was sent")
        T("lens-summarize").click(); pg.wait_for_timeout(300)
        assert asks()[-1]["task"] == {"type": "summarize"}
    check("translate (language is remembered) and summarise use the text", translate)

    def stop_and_error():
        J("window.__harness.lens.setScript({chunks:['One ','two ','three ','four ','five '], delayMs:150})")
        T("lens-explain").click(); expect(T("lens-streaming")).to_contain_text("One")
        expect(T("lens-identify")).to_be_disabled()
        T("lens-stop").click(); expect(T("lens-streaming")).to_have_count(0)
        expect(T("lens-answer").last).to_contain_text("One")
        assert "five" not in T("lens-answer").last.inner_text()
        J("window.__harness.lens.setScript({chunks:[], error:'The model is not installed.'})")
        T("lens-explain").click(); expect(T("lens-error")).to_contain_text("The model is not installed.")
        n = len(asks()); q = T("lens-question").count(); J("window.__harness.lens.setScript({chunks:['Fine.']})"); T("lens-retry").click()
        expect(T("lens-answer").last).to_contain_text("Fine."); expect(T("lens-error")).to_have_count(0)
        assert len(asks()) == n and calls()[-1] == {"do": "again"}; expect(T("lens-question")).to_have_count(q)  # the question is not put twice
    check("an answer can be stopped, and an error explained and tried again", stop_and_error)

    def codes():
        show({"codes": [{"type": "link", "url": "https://example.com/menu"}, {"type": "wifi", "name": "Cafe", "password": "secret-pw", "security": "WPA"}]})
        expect(T("lens-code")).to_have_count(2); expect(T("lens-answer")).to_have_count(0)
        expect(T("lens-no-text")).to_have_count(0)
        assert "secret-pw" not in pg.inner_text("body"), "a password is not put on the screen"
        T("lens-code-copy").nth(1).click(); pg.wait_for_timeout(100); assert clip() == "secret-pw"
        T("lens-code-mark").nth(1).click(); pg.wait_for_timeout(100); assert clip() == "secret-pw"
        T("lens-code-mark").first.click(); pg.wait_for_timeout(100); assert calls()[-1]["do"] == "open"
        T("lens-code-open").click(); pg.wait_for_timeout(100)
        assert calls()[-1] == {"do": "open", "arg": "https://example.com/menu"}
    check("QR codes: links open after a click, a Wi-Fi password is copied but not shown; a new picture starts afresh", codes)

    def empty_and_reading():
        show({"text": ""}); expect(T("lens-no-text")).to_have_text("There is no text in this picture.")
        expect(T("lens-summarize")).to_have_count(0)
        show({"textProblem": "Windows has no text recognition language installed."}); expect(T("lens-no-text")).to_contain_text("no text recognition language")
        J("window.__harness.lens.holdReading(true)"); show({"text": "late"}); expect(T("lens-reading")).to_be_visible()
        # another picture arrives while the first is still being read: the first one's text must not appear
        J("() => { const L = window.__harness.lens; L.show({found: {text: 'newest'}}); L.holdReading(false); }"); pg.wait_for_timeout(300)
        expect(T("lens-text")).to_have_text("newest")
    check("no text, a missing language and slow reading are explained", empty_and_reading)

    def permission():
        J("window.__harness.lens.setInfo({provider:'OpenAI', model:'gpt-x', local:false}); window.__harness.lens.setScript({chunks:['Ok.']})")
        show({"text": "private"}); n = len(asks())
        T("lens-explain").click(); expect(T("lens-consent")).to_contain_text("Send this to OpenAI?")
        assert len(asks()) == n, "nothing is sent before the answer"
        pg.keyboard.press("Escape"); expect(T("lens-consent")).to_have_count(0); assert len(asks()) == n
        assert calls()[-1]["do"] != "close", "Escape closed the question, not the window"
        T("lens-explain").click(); T("lens-allow-once").click(); expect(T("lens-answer")).to_contain_text("Ok.")
        assert asks()[-1]["once"] is True and stored().get("cloud") is not True
        T("lens-identify").click(); expect(T("lens-answer")).to_have_count(2)  # same picture: not asked again
        show({"text": "another"}); T("lens-explain").click(); expect(T("lens-consent")).to_be_visible()  # another picture: asked again
        T("lens-allow-always").click(); expect(T("lens-answer")).to_contain_text("Ok.")
        assert stored()["cloud"] is True
        show({"text": "third"}); T("lens-explain").click(); expect(T("lens-answer")).to_contain_text("Ok."); expect(T("lens-consent")).to_have_count(0)
    check("nothing goes to an online provider without permission, for one picture or for all", permission)

    def text_only_model():
        J("window.__harness.lens.setInfo({sees:false})")
        show({"text": "words"}); expect(T("lens-identify")).to_have_count(0); expect(T("lens-explain")).to_be_visible()
        expect(T("lens-where")).to_contain_text("cannot look at pictures")
        show({"text": ""}); expect(T("lens-explain")).to_have_count(0)
        J("window.__harness.lens.setInfo({sees:true, problem:'No API key is saved for OpenAI. Add one in Settings > Assistant.'})")
        show({"text": "words"}); expect(T("lens-setup")).to_contain_text("No API key"); expect(T("lens-input")).to_have_count(0)
        T("lens-copy-text").click(); expect(T("lens-note")).to_have_text("Text copied")
        # the web search has its own key and does not need the assistant
        expect(T("lens-find")).to_have_count(0)
        J("window.__harness.patchSettings({lens:{webMatches:true}})"); J("() => { window.__harness.lens.setKey('not-a-real-key'); window.__harness.lens.show({found:{text:'x'}}); }")
        T("lens-find").click(); expect(T("lens-web")).to_be_visible(); expect(T("lens-setup")).to_be_visible()
        J("() => { window.__harness.lens.setKey(null); window.__harness.lens.setInfo({problem:null}); }"); J("window.__harness.patchSettings({lens:{webMatches:false}})")
    check("only actions that can work are offered; without AI the text still works", text_only_model)

    def tools_and_close():
        show({"text": "x"})
        for i, d in (("lens-copy-picture", "copyPicture"), ("lens-save-picture", "savePicture"), ("lens-picture-search", "pictureSearch"), ("lens-again", "start")):
            T(i).click(); pg.wait_for_timeout(80); assert calls()[-1] == {"do": d}, (i, calls()[-1])
        pg.keyboard.press("Escape"); pg.wait_for_timeout(80); assert calls()[-1] == {"do": "close"}
        J("window.__harness.lens.show({image: null, width: 0})"); expect(T("lens-problem")).to_contain_text("nothing to look at")
    check("picture tools, a new selection, Escape closes", tools_and_close)

    # ---------------- settings, with the web search key ----------------
    sp = watch(ctx.new_page()); sp.set_viewport_size({"width": 1000, "height": 760})
    sp.goto(BASE + "/settings.html?page=lens"); sp.wait_for_selector('[data-testid="lens-privacy"]')
    S = lambda i: sp.locator(f'[data-testid="{i}"]')
    sset = lambda: json.loads(sp.evaluate("localStorage.getItem('islet-test-settings')"))["lens"]

    def settings():
        expect(S("lens-privacy")).to_contain_text("only when you ask")
        S("lens-hotkey-clear").click(); sp.wait_for_timeout(150); assert sset()["hotkey"] == ""
        S("lens-hotkey-default").click(); sp.wait_for_timeout(150); assert sset()["hotkey"] == "Alt+L"
        S("lens-model").fill("llava"); S("lens-model").press("Enter"); sp.wait_for_timeout(200); assert sset()["model"] == "llava"
        expect(S("lens-ai-state")).to_contain_text("llava")
        sp.evaluate("window.__harness.lens.setInfo({problem:'No API key is saved for OpenAI. Add one in Settings > Assistant.'})"); S("lens-cloud").click(); sp.wait_for_timeout(100); S("lens-cloud").click()
        expect(S("lens-ai-state")).to_contain_text("needs no key"); S("lens-setup-ai").click(); expect(S("page-assistant")).to_have_attribute("aria-current", "page")
        S("page-lens").click(); sp.evaluate("window.__harness.lens.setInfo({problem:null})")
        S("lens-cloud").click(); sp.wait_for_timeout(150); assert sset()["cloud"] is False  # was turned on from the window
        S("lens-hotkey").click(); sp.keyboard.press("Alt+Space"); sp.wait_for_timeout(200); expect(S("lens-hotkey-clash")).to_be_visible()
        S("lens-hotkey").click(); sp.keyboard.press("Alt+L"); sp.wait_for_timeout(200); expect(S("lens-hotkey-clash")).to_have_count(0)
    check("settings: shortcut, clash, model and permission are saved", settings)

    def key():
        expect(S("lens-key")).to_have_count(0); expect(S("lens-web-state")).to_have_text("Off"); S("lens-web-on").click()
        expect(S("lens-web-state")).to_have_text("Key missing"); expect(S("lens-key-check")).to_be_disabled()
        expect(S("lens-key-state")).to_contain_text("No key saved")
        S("lens-key").fill("abc"); S("lens-key-save").click(); expect(S("lens-key-error")).to_be_visible()
        value = "not-a-real-key-" + "1" * 12
        S("lens-key").fill(value); S("lens-key-save").click(); expect(S("lens-key-state")).to_contain_text("Key saved")
        assert S("lens-key").input_value() == "" and value not in sp.evaluate("JSON.stringify(localStorage)")
        expect(S("lens-web-state")).to_have_text("Ready")
        S("lens-key-check").click(); expect(S("lens-key-ok")).to_be_visible()
        sp.evaluate("window.__harness.lens.setWeb('Google did not accept the key. Check it in Settings > Lens.')")
        S("lens-key-check").click(); expect(S("lens-key-error")).to_contain_text("did not accept"); expect(S("lens-key-ok")).to_have_count(0)
        S("lens-key-clear").click(); expect(S("lens-key-state")).to_contain_text("No key saved"); expect(S("lens-web-state")).to_have_text("Key missing")
        S("lens-enabled").click(); sp.wait_for_timeout(150); expect(S("lens-hotkey")).to_have_count(0)
        S("lens-enabled").click()
    check("settings: the Cloud Vision key is saved apart from the settings and can be removed", key)

    def web():
        J("window.__harness.patchSettings({lens:{webMatches:true}})"); J("window.__harness.lens.show({found:{text:'x'}})"); pg.wait_for_timeout(200)
        expect(T("lens-find")).to_have_count(0)  # no key
        J("""() => { const L = window.__harness.lens; L.setWeb({guess:'eiffel tower', about:['Paris'], pages:[{url:'https://example.com/p', title:'The tower', site:'example.com'}]}); L.setKey('not-a-real-key'); L.show({found:{text:'x'}}); }"""); pg.wait_for_timeout(200)
        T("lens-find").click(); expect(T("lens-web")).to_contain_text("eiffel tower"); T("lens-page").click(); pg.wait_for_timeout(80)
        assert calls()[-1] == {"do": "open", "arg": "https://example.com/p"}
        J("window.__harness.lens.setWeb('Google did not accept the key. Check it in Settings > Lens.')"); T("lens-find").click(); expect(T("lens-web")).to_contain_text("did not accept the key")
    check("find on the web needs the option and a key, shows pages, and explains errors", web)

    # ---------------- selection layer ----------------
    def overlay():
        op = watch(ctx.new_page()); op.set_viewport_size({"width": 800, "height": 500})
        op.goto(BASE + "/overlay.html?i=1&lens=1"); op.wait_for_selector('[data-testid="overlay"]')
        expect(op.locator('[data-testid="overlay-hint"]')).to_contain_text("what you want to look at")
        op.keyboard.press("Enter"); op.wait_for_timeout(150)
        c = [x for x in op.evaluate("window.__harness.screenshotCalls") if x["type"] == "regionSelect"]
        assert len(c) == 1 and (c[0]["monitor"], c[0]["x0"], c[0]["y0"], c[0]["x1"], c[0]["y1"]) == (1, 0, 0, 800, 500), c
        op.close()
    check("the selection layer says what it is for, and Enter takes the whole screen", overlay)

    def pick_window():
        op = watch(ctx.new_page()); op.set_viewport_size({"width": 800, "height": 500})
        url = BASE + "/overlay.html?i=0&windows=[[100,100,200,150],[250,120,300,300],[0,0,800,500]]"
        O = lambda i: op.locator(f'[data-testid="{i}"]')
        done = lambda: [(x["type"], x.get("index")) for x in op.evaluate("window.__harness.screenshotCalls")]
        op.goto(url); O("overlay").wait_for(); expect(O("overlay-hint")).to_contain_text("a window")
        op.mouse.move(270, 200); expect(O("overlay-size")).to_have_text("200 × 150")  # the front one of two
        op.mouse.move(400, 300); expect(O("overlay-size")).to_have_text("300 × 300")
        op.mouse.down(); op.mouse.up(); op.wait_for_timeout(100); assert done() == [("regionWindow", 1)], done()
        op.goto(url); O("overlay").wait_for(); op.wait_for_timeout(100)
        op.keyboard.press("Tab"); op.keyboard.press("Tab"); expect(O("overlay-size")).to_have_text("300 × 300")
        op.keyboard.press("Shift+Tab"); op.keyboard.press("Enter"); op.wait_for_timeout(100); assert done()[-1] == ("regionWindow", 0), done()
        op.goto(url); O("overlay").wait_for(); op.mouse.move(150, 150); op.mouse.down(); op.mouse.move(420, 380, steps=4)
        expect(O("overlay-selection")).to_be_visible(); op.mouse.up(); op.wait_for_timeout(100); assert done()[-1][0] == "regionSelect", "a drag over a window is still an area"
        op.close()
    check("a window is picked with a click or with Tab and Enter", pick_window)

    # ---------------- island ----------------
    def island():
        ip = watch(ctx.new_page()); ip.set_viewport_size({"width": 700, "height": 420})
        ip.goto(BASE + "/index.html"); ip.wait_for_selector('[data-testid="island"]')
        ip.evaluate("window.__harness.emitIslandToggle()"); ip.wait_for_timeout(900)
        ip.locator('[data-testid="tab-assistant"]').click(); ip.locator('[data-testid="btn-lens"]').click(); ip.wait_for_timeout(700)
        assert ip.evaluate("window.__harness.lens.calls")[-1] == {"do": "start"}
        isl = ip.locator('[data-testid="island"]'); assert isl.get_attribute("data-expanded") == "false", "the island gets out of the way"
        sid = ip.evaluate("window.__harness.addShot({w:300,h:200})")
        ip.evaluate("window.__harness.emitIslandToggle()"); ip.wait_for_timeout(900)
        ip.locator('[data-testid="tab-screenshot"]').click(); ip.locator('[data-testid="shot-thumb"]').first.click(); ip.locator('[data-testid="preview-lens"]').click(); ip.wait_for_timeout(100)
        assert ip.evaluate("window.__harness.lens.calls")[-1] == {"do": "openShot", "arg": sid}
        ip.locator('[data-testid="preview-close"]').click()
        ip.locator('[data-testid="shot-lens"]').first.click(); ip.wait_for_timeout(100); assert len([c for c in ip.evaluate("window.__harness.lens.calls") if c["do"] == "openShot"]) == 2
        # a copied picture
        ip.evaluate("window.__harness.patchSettings({clipboard: {enabled: true}})"); ip.wait_for_timeout(150)
        ip.evaluate("window.__harness.clipboardCopyExternal({kind: 'image'})"); ip.wait_for_timeout(150)
        ip.locator('[data-testid="tab-clipboard"]').click(); ip.locator('[data-testid="clip-lens"]').click(); ip.wait_for_timeout(100)
        assert ip.evaluate("window.__harness.lens.calls")[-1]["do"] == "clip"
        # "Continue in the assistant" opens that chat
        ip.locator('[data-testid="tab-assistant"]').click(); ip.locator('[data-testid="assistant-input"]').wait_for()
        ip.evaluate("window.__harness.emitIslandToggle()"); ip.wait_for_timeout(700)
        ip.evaluate("window.__harness.lens.emitAssistantOpen('none')"); ip.wait_for_timeout(900)
        assert isl.get_attribute("data-expanded") == "true" and ip.locator('[data-testid="assistant-panel"]').is_visible()
        ip.close()
    check("Lens starts from the assistant, a screenshot and a copied picture, and hands its chat to the assistant", island)

    check("no page errors", lambda: None if not errors else (_ for _ in ()).throw(AssertionError(errors[:3])))
    b.close()

print(f"{sum(results)}/{len(results)} passed")
sys.exit(0 if all(results) else 1)

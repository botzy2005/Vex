"""Utilities (redesign stage 9): the Quick Launcher redesign (neutral selection, the selected row says what Enter does,
clickable examples, status left / keys right, Markdown answers), the screenshot editor's single accent, and clipboard
rows whose actions appear on hover or focus. Run against `npm run dev` (test backend)."""
import json
import sys
from playwright.sync_api import sync_playwright, expect

BASE = "http://localhost:1420"
results = []
CLEAR = "rgba(0, 0, 0, 0)"


def check(name, fn):
    try:
        fn(); results.append(True); print("PASS", name)
    except Exception as e:
        results.append(False); print("FAIL", name, "->", str(e)[:600])


def seed(settings):
    return f"try{{if(!sessionStorage.getItem('seeded')){{localStorage.setItem('islet-test-settings', {json.dumps(json.dumps(settings))});sessionStorage.setItem('seeded','1')}}}}catch(e){{}}"


with sync_playwright() as p:
    b = p.chromium.launch()
    errors = []

    # ---------------------------------------------------------------- Quick Launcher
    ctx = b.new_context(viewport={"width": 700, "height": 560}, permissions=["clipboard-read", "clipboard-write"])
    pg = ctx.new_page()
    pg.on("pageerror", lambda e: errors.append(str(e)))
    pg.goto(BASE + "/launcher.html"); pg.wait_for_selector('[data-testid="launcher"]')
    inp = pg.locator('[data-testid="lx-input"]')
    rows = pg.locator('[data-testid="lx-row"]')
    css = lambda loc, prop: loc.evaluate(f"e=>getComputedStyle(e).{prop}")

    def fresh():
        pg.evaluate("()=>{window.__harness.launcher.reset();window.__harness.launcher.emitOpen();}"); pg.wait_for_timeout(250)

    def type_(t):
        inp.fill(""); inp.type(t, delay=5); pg.wait_for_timeout(300)

    def try_examples():
        fresh()
        tries = pg.locator('[data-testid="lx-try"]')
        assert tries.count() == 4, tries.count()
        tries.filter(has_text="245 * 18").click(); pg.wait_for_timeout(400)
        assert inp.input_value() == "245 * 18", inp.input_value()
        assert pg.evaluate("document.activeElement?.dataset.testid") == "lx-input", "focus should return to the search box"
        expect(rows.first).to_contain_text("4410")
    check("the empty launcher's examples type themselves into the search box", try_examples)

    def selection_is_neutral():
        fresh(); type_("co")
        sel = pg.locator('[data-testid="lx-row"][data-selected="true"]')
        # the raised fill is one element that travels between the rows
        glide = pg.locator('[data-testid="lx-glide"]'); pg.wait_for_timeout(200)
        assert css(glide, "backgroundColor") != CLEAR
        g, r = glide.bounding_box(), sel.bounding_box()
        assert abs(g["y"] - r["y"]) < 2 and abs(g["height"] - r["height"]) < 2, (g, r)
        assert css(sel, "boxShadow") == "none", css(sel, "boxShadow")
        before = sel.evaluate("e=>getComputedStyle(e,'::before').content")
        assert before in ("none", "normal", ""), f"no accent bar: {before}"
        unsel = rows.nth(1)
        assert css(unsel, "backgroundColor") == CLEAR
    check("the selected row is a neutral raised fill (no accent bar or ring)", selection_is_neutral)

    def enter_hint():
        fresh(); type_("co")
        hint = pg.locator('[data-testid="lx-enter"]')
        expect(hint).to_have_count(1); expect(hint).to_be_visible(); expect(hint).to_contain_text("Open")
        assert css(hint.locator("kbd"), "backgroundColor") != CLEAR
        assert pg.locator('[data-testid="lx-row"]:not([data-selected="true"]) .lx-enter:visible').count() == 0
        type_("calc 2+3"); expect(pg.locator('[data-testid="lx-enter"]')).to_contain_text("Copy")
        type_("explain how tcp works"); expect(pg.locator('[data-testid="lx-enter"]')).to_contain_text("Ask")
        pg.keyboard.press("ArrowDown"); pg.wait_for_timeout(150)
        expect(pg.locator('[data-testid="lx-enter"]')).to_contain_text("Search")
    check("the selected row shows what Enter will do (Open, Copy, Ask, Search)", enter_hint)

    def footer_layout():
        fresh(); type_("co")
        keys = pg.locator('[data-testid="lx-keys"]').bounding_box()
        foot = pg.locator(".lx-foot").bounding_box()
        assert keys["x"] + keys["width"] > foot["x"] + foot["width"] - 20, "keys sit on the right"
        # Pin and the other things a result can do are one menu, not a row of shortcuts.
        pg.locator('[data-testid="lx-actions"]').click()
        expect(pg.locator('[data-testid="lx-do-pin"]')).to_be_visible()
        pg.keyboard.press("Escape"); expect(pg.locator('[data-testid="lx-menu"]')).to_have_count(0)
    check("the footer puts the keys on the right", footer_layout)

    def section_sentence_case():
        fresh(); type_("co")
        sec = pg.locator('[data-testid="lx-section"]').first
        assert css(sec, "textTransform") == "none"
        assert sec.inner_text().strip() == "Applications", sec.inner_text()
    check("section headings are sentence case", section_sentence_case)

    def ai_markdown():
        fresh(); type_("explain how tcp works")
        pg.evaluate("window.__harness.launcher.setAiScript({chunks:['TCP is **reliable**:\\n\\n- ordered\\n- checked'], delayMs:30})")
        pg.locator('[data-testid="lx-row"][data-category="ai"]').click(); pg.wait_for_timeout(800)
        ans = pg.locator('[data-testid="lx-ai-answer"]')
        assert ans.locator("strong").inner_text() == "reliable"
        assert ans.locator("li").count() == 2
        assert pg.locator(".lx-ai-kind svg").count() == 1
        pg.locator('[data-testid="lx-ai-copy"]').click(); pg.wait_for_timeout(200)
        assert "**reliable**" in pg.evaluate("navigator.clipboard.readText()"), "Copy answer copies the original text"
        pg.evaluate("window.__harness.launcher.setAiScript({})")
    check("AI answers render Markdown, and Copy answer copies the original text", ai_markdown)

    def launcher_light():
        pg.evaluate("window.__harness.patchSettings && window.__harness.patchSettings({appearance:{theme:'light'}})"); pg.wait_for_timeout(300)
        fresh(); type_("co")
        assert css(pg.locator('[data-testid="lx-glide"]'), "backgroundColor") != CLEAR
        pg.evaluate("window.__harness.patchSettings && window.__harness.patchSettings({appearance:{theme:'dark'}})")
    check("the launcher's selection holds up in Daylight", launcher_light)
    ctx.close()

    # ---------------------------------------------------------------- screenshot editor
    ctx = b.new_context(viewport={"width": 1100, "height": 760})
    ip = ctx.new_page(); ip.goto(BASE + "/index.html"); ip.wait_for_selector('[data-testid="island"]')
    sid = ip.evaluate("([w,h]) => window.__harness.addShot({w,h})", [640, 400])
    ep = ctx.new_page(); ep.on("pageerror", lambda e: errors.append(str(e)))
    ep.goto(f"{BASE}/editor.html?id={sid}"); ep.wait_for_selector('[data-testid="editor-canvas"]'); ep.wait_for_timeout(500)

    def editor_one_accent():
        acc = ep.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--vex-accent').trim()")
        accent_rgb = ep.evaluate("c=>{const d=document.createElement('i');d.style.color=c;document.body.append(d);const r=getComputedStyle(d).color;d.remove();return r}", acc)
        active = ep.locator('.ed-tool[data-active="true"]')
        assert active.count() >= 1
        assert active.first.evaluate("e=>getComputedStyle(e).backgroundColor") != accent_rgb, "the chosen tool should not be an accent block"
        filled = ep.evaluate("""(acc) => [...document.querySelectorAll('.ed-bar button')].filter(b => getComputedStyle(b).backgroundColor === acc).map(b => b.textContent.trim())""", accent_rgb)
        assert filled == ["Save"], filled
    check("editor: Save is the only accent button; the chosen tool is a raised neutral", editor_one_accent)

    def editor_tools_still_switch():
        tools = ep.locator(".ed-tool:not(:disabled)")
        n = tools.count()
        tools.nth(n - 1 if n > 1 else 0).click(); ep.wait_for_timeout(150)
        assert ep.locator('.ed-tool[data-active="true"]').count() >= 1
    check("editor: choosing a tool still marks it as chosen", editor_tools_still_switch)
    ctx.close()

    # ---------------------------------------------------------------- clipboard
    ctx = b.new_context(viewport={"width": 900, "height": 520})
    ctx.add_init_script(seed({"clipboard": {"enabled": True}}))
    cp = ctx.new_page(); cp.on("pageerror", lambda e: errors.append(str(e)))
    cp.goto(BASE + "/index.html"); cp.wait_for_selector('[data-testid="island"]')
    for t in ("first note", "second note"):
        cp.evaluate("t=>window.__harness.clipboardCopyExternal({kind:'text', text:t})", t); cp.wait_for_timeout(150)
    isl = cp.locator('[data-testid="island"]'); isl.hover(); cp.wait_for_timeout(900)
    if isl.get_attribute("data-expanded") != "true":
        cp.evaluate("window.__harness.emitIslandToggle()"); cp.wait_for_timeout(900)
    cp.locator('[data-testid="tab-clipboard"]').click(); cp.wait_for_timeout(400)

    def clip_actions_on_hover():
        cp.mouse.move(5, 5); cp.wait_for_timeout(50)
        isl.hover(); cp.wait_for_timeout(200)
        item = cp.locator('[data-testid="clip-item"]').first
        cp.locator('[data-testid="clip-search"]').hover(); cp.wait_for_timeout(250)
        assert float(item.locator('[data-testid="clip-pin"]').evaluate("e=>getComputedStyle(e).opacity")) < 0.1
        item.hover(); cp.wait_for_timeout(250)
        assert float(item.locator('[data-testid="clip-pin"]').evaluate("e=>getComputedStyle(e).opacity")) > 0.9
        cp.locator('[data-testid="clip-search"]').hover(); cp.wait_for_timeout(100)
        item.locator('[data-testid="clip-copy"]').focus(); cp.wait_for_timeout(250)
        assert float(item.locator('[data-testid="clip-delete"]').evaluate("e=>getComputedStyle(e).opacity")) > 0.9, "keyboard focus shows the actions too"
    check("clipboard: row actions appear on hover or keyboard focus", clip_actions_on_hover)

    def clip_pinned_label():
        item = cp.locator('[data-testid="clip-item"]').last
        item.hover(); item.locator('[data-testid="clip-pin"]').click(); cp.wait_for_timeout(350)
        pinned = cp.locator('[data-testid="clip-item"][data-pinned="true"]')
        expect(pinned).to_have_count(1)
        expect(pinned.locator(".clip-meta")).to_contain_text("Pinned")
        cp.locator('[data-testid="clip-search"]').hover(); cp.wait_for_timeout(250)
        assert float(pinned.locator('[data-testid="clip-pin"]').evaluate("e=>getComputedStyle(e).opacity")) > 0.9, "a pinned entry keeps its pin visible"
    check("clipboard: a pinned entry says so and keeps its pin visible", clip_pinned_label)
    ctx.close()

    check("no page errors", lambda: (_ for _ in ()).throw(AssertionError(errors)) if errors else None)
    b.close()

print(f"{sum(results)}/{len(results)} utilities redesign checks passed")
sys.exit(0 if all(results) else 1)

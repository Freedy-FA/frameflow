"""Browser verification for clip-local word edits and optional local recognition."""
from pathlib import Path
import os
import sys
import tempfile

from playwright.sync_api import sync_playwright
from editor_phrase import sentence
from editor_smoke import server


def verify(c, base, url, original, aligned=False):
    shots = Path("target/editor-ui")
    shots.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER", "msedge" if os.name=="nt" else "chromium"))
        p = browser.new_page(viewport={"width":1440,"height":960},locale="zh-CN")
        el = p.locator
        errors = []
        p.on("pageerror",lambda err:(print(err),errors.append(str(err))))
        p.on("response",lambda r:errors.append((r.url,r.status)) if r.status>=400 else None)
        p.set_default_timeout(15000)
        def click(action):
            el('[data-ed="'+action+'"]:visible').first.click()
        def ready():
            p.wait_for_function("document.querySelector('#ed-phrase [data-hear=full]')?.disabled===false")
        def shot(name):
            assert el('#ed-phrase').evaluate("e=>e.scrollWidth<=e.clientWidth+1")
            p.screenshot(path=shots/("phrase-"+name+".png"))
        rev = original["revision"]
        def wait(v):
            p.wait_for_function("""v=>document.querySelector('#ed-version')?.textContent.endsWith('v'+v)
              && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""",arg=v)
        try:
            p.goto(base+"/#timeline/"+original["id"])
            wait(rev)
            click("transcript")
            click("phrase")
            ready()
            if aligned:
                el("#ep-align").click()
                p.wait_for_function("document.querySelectorAll('.ep-timed').length>=2", timeout=90000)
                el(".ep-timed").first.click()
                assert not el("#ep-review").is_disabled()
                shot("aligned")
                el('[data-hear="cut"]').click()
                p.wait_for_function("!document.querySelector('.ep-wave i').hidden")
                p.keyboard.press("Escape")
                assert not errors,errors
                assert c.get(url).json() == original
                return
            assert el("#ep-align").is_disabled()
            assert el("#ep-review").is_disabled()
            chars = el(".ep-text button")
            chars.nth(1).click()
            chars.nth(2).click(modifiers=["Shift"])
            assert el(".ep-result p").inner_text()=="海风"
            wave=el(".ep-wave").bounding_box()
            p.mouse.move(wave["x"]+wave["width"]*30.5/90,wave["y"]+30)
            p.mouse.down()
            p.mouse.move(wave["x"]+wave["width"]*59.5/90,wave["y"]+42,steps=5)
            p.mouse.up()
            assert el("#ep-in").input_value()=="30" and el("#ep-out").input_value()=="60"
            el("#ep-in").press("ArrowLeft")
            assert el("#ep-in").input_value()=="29"
            el("#ep-in").press("ArrowRight")
            for action in ["full","cut","join"]:
                b=el('[data-hear="'+action+'"]')
                b.click()
                p.wait_for_function("!document.querySelector('.ep-wave i').hidden")
                assert b.get_attribute("aria-pressed")=="true"
                b.click()
            shot("desktop")
            el("#ep-review").click()
            el(".ed-plan").wait_for()
            assert "海风" in el(".ed-plan").inner_text()
            assert c.get(url).json()==original
            click("phrase")
            ready()
            assert el("#ep-in").input_value()=="30" and el("#ep-out").input_value()=="60"
            p.set_viewport_size({"width":360,"height":760})
            shot("narrow")
            el("#ep-review").click()
            el("#ed-phrase").wait_for(state="detached")
            p.set_viewport_size({"width":1440,"height":960})
            click("compare-plan")
            assert el("#ed-ab-range").input_value()=="15"
            p.keyboard.press("Escape")
            click("apply-suggestion")
            wait(rev+1)
            assert c.get(url).json()["transcript"] == [dict(text="海风",start=0,end=60)]
            p.reload()
            wait(rev+1)
            click("undo")
            wait(rev+2)
            assert c.get(url).json()["timeline"]==original["timeline"]
            click("transcript")
            click("edit-line")
            el("#ed-line-form textarea").evaluate("e=>e.setSelectionRange(1,3)")
            el("#ed-line-form [data-ed=phrase]").click()
            ready()
            assert el(".ep-result p").inner_text()=="海风"
            p.keyboard.press("Escape")
            assert el("#ed-line-form").is_visible() and not errors,errors
            print("Word selection, waveform, 3 auditions, A/B, mobile, apply, reload, undo and text preselection passed.")
        except Exception:
            print(errors,el("#ed-message").text_content(), el("#ep-note").all_text_contents())
            p.screenshot(path=shots/"phrase-error.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    app=Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        with server(app,root) as (c,base):
            url, p=sentence(root,c,base)
            verify(c,base,url,p)

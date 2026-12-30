"""Offline transcript search, individual auditions and aligned A/B joins."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright
from editor_cleanup import example
from editor_smoke import server


def run(c, base, url, original):
    shots = Path("target/editor-ui")
    shots.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        b = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium"))
        p = b.new_page(viewport={"width":1440,"height":960},locale="zh-CN")
        p.set_default_timeout(10000)
        errors=[]
        p.on("pageerror",lambda e: errors.append(str(e)))
        p.on("response",lambda r: errors.append((r.url,r.status)) if r.status>=400 else None)
        el=p.locator

        def action(name):
            el('[data-ed="'+name+'"]:visible').first.click()

        def wait(v):
            p.wait_for_function("""v=>document.querySelector('#ed-version')?.textContent.endsWith('v'+v)
              && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""",arg=v)

        def confirm(n,left,right):
            el('[data-adjust="'+str(n)+'"]').click()
            p.wait_for_function("document.querySelector('#ed-phrase [data-hear=full]')?.disabled===false")
            el("#ep-in").fill(str(left))
            el("#ep-out").fill(str(right))
            assert el("#ep-review").inner_text()=="保留切点"
            el('[data-hear="join"]').click()
            p.wait_for_function("!document.querySelector('.ep-wave i').hidden")
            el("#ep-review").click()
            el("#ed-phrase").wait_for(state="detached")

        def capture(name):
            assert el("#ed-cleanup").evaluate("e=>e.scrollWidth<=e.clientWidth+1")
            p.screenshot(path=shots/("cleanup-"+name+".png"))

        rev=original["revision"]
        try:
            p.goto(base+"/#timeline/"+original["id"])
            wait(rev)
            action("transcript")
            el('[data-sentence="3"]').check()
            el("#ed-line-search").fill("风吹")
            action("cleanup")
            el("#ec-list article").nth(1).wait_for()
            assert el("#ec-list article").count()==2 and el("#ec-scope").input_value()=="picked"
            assert el("#ec-review").is_disabled() and el("#ec-align").is_disabled()
            p.keyboard.press("Escape")
            assert c.get(url).json()==original
            el("#ed-line-search").fill("")
            action("none-lines")
            action("cleanup")
            el("#ec-list article").nth(3).wait_for()
            assert el("#ec-list input:checked").count()==1
            assert el("#ec-list input:disabled").count()==3
            confirm(0,6,9)
            confirm(1,24,30)
            confirm(3,60,66)
            assert el("#ec-list input:checked").count()==4
            capture("desktop")
            p.set_viewport_size({"width":360,"height":760})
            capture("mobile")
            el("#ec-all").click()
            assert el("#ec-review").is_disabled()
            el("#ec-all").click()
            el("#ec-review").click()
            el(".ed-plan").wait_for()
            p.set_viewport_size({"width":1440,"height":960})
            assert el(".ed-plan [data-review]").count()==4
            el(".ed-plan [data-review]").nth(1).uncheck()
            p.wait_for_function("document.querySelector('.ed-plan>b').textContent.includes('3 / 4')")
            action("cleanup")
            assert el("#ec-list input:checked").count()==3
            el("#ec-list input").nth(1).check()
            el("#ec-review").click()
            el("#ed-cleanup").wait_for(state="detached")
            assert c.get(url).json()==original
            action("compare-plan")
            assert el("#ed-ab-range").input_value()=="0"
            el("#ec-next").click()
            assert el("#ed-ab-range").input_value()=="6"
            p.keyboard.press("a")
            assert el("#ed-ab-range").input_value()=="9"
            el("#ec-next").click()
            el("#ec-next").click()
            assert el("#ed-ab-range").input_value()=="45"
            p.keyboard.press("b")
            assert el("#ed-ab-range").input_value()=="6"
            assert el("#ec-next").is_disabled()
            el("#ec-replay").click()
            p.wait_for_function("Number(document.querySelector('#ed-ab-range').value)>9")
            p.keyboard.press("Escape")
            action("apply-suggestion")
            wait(rev+1)
            assert c.get(url).json()["frames"]==45
            p.reload()
            wait(rev+1)
            action("undo")
            wait(rev+2)
            assert c.get(url).json()["timeline"]==original["timeline"]
            assert not errors,errors
            print("Filtered scope, manual timing, waveform auditions, mobile, reselection, four A/B joins, apply and reload/undo passed.")
        except Exception:
            print(errors,el("#ed-message").all_text_contents(),el("#ec-note").all_text_contents(),el("#ep-note").all_text_contents())
            p.screenshot(path=shots/"cleanup-error.png")
            raise
        finally:
            b.close()


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as folder:
        root=Path(folder)
        with server(Path(sys.argv[1]).resolve(),root) as (c,base):
            url,original=example(root,c,base)
            run(c,base,url,original)

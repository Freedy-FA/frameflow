"""Highlight one word with manual timing, preview, change timing and undo."""
from pathlib import Path
import os
import sys
import tempfile
from playwright.sync_api import sync_playwright
from editor_smoke import server
from editor_story import prepare


def run(c,base,url,data):
    shots=Path("target/editor-ui")
    shots.mkdir(exist_ok=True,parents=True)
    with sync_playwright() as pw:
        b=pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium"))
        p=b.new_page(viewport={"width":1440,"height":960},locale="zh-CN")
        p.set_default_timeout(13000)
        el=p.locator
        errors=[]
        p.on("pageerror",lambda e:errors.append(str(e)))
        p.on("response",lambda r:errors.append((r.status,r.url)) if r.status>=400 else None)
        def click(cmd):
            el('[data-ed="'+cmd+'"]:visible').first.click()

        def revision(v):
            p.wait_for_function("""n=>document.querySelector('#ed-version')?.textContent.endsWith('v'+n)
              && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""",arg=v)

        def check_word(text):
            selector="#ed-compare .ed-word" if el("#ed-compare").count() else "#ed-letters .ed-word"
            if text:
                word=el(selector)
                assert word.inner_text()==text
                assert word.evaluate("""e=>getComputedStyle(e).color==='rgb(255, 229, 96)' &&
                  getComputedStyle(e).position==='static' && e.getBoundingClientRect().width>2""")
            else:
                assert not el(selector).count()

        try:
            p.goto(base+"/#timeline/"+data["id"])
            revision(2)
            click("transcript")
            click("edit-line")
            el("#ed-line-form textarea").evaluate("e=>e.setSelectionRange(0,2)")
            click("emphasis")
            el("#ep-in").fill("7")
            el("#ep-out").fill("19")
            assert el(".ep-result mark").inner_text()=="清晨"
            assert not el("[data-hear=join]").is_visible()
            el("#ep-review").click()
            el(".ed-plan").wait_for()
            assert c.get(url).json()==data
            click("compare-plan")
            el("#ed-ab-range").fill("10")
            check_word("清晨")
            p.keyboard.press("a")
            check_word(None)
            p.keyboard.press("b")
            check_word("清晨")
            el("#ed-ab-range").fill("19")
            check_word(None)
            p.keyboard.press("Escape")
            click("apply-suggestion")
            revision(3)
            el("#ed-range").fill("7")
            check_word("清晨")
            el("#ed-range").fill("6")
            check_word(None)
            p.reload()
            revision(3)
            el("#ed-range").fill("12")
            check_word("清晨")
            click("transcript")
            el("#ed-line-search").fill("清晨")
            click("cleanup")
            el("#ec-saved").click()
            el("#ec-review").click()
            assert "00:00:07" in el(".ed-plan").inner_text()
            click("dismiss")
            el("#ed-line-search").fill("")
            click("edit-line")
            el("[data-word='0']").click()
            assert el("#ep-in").input_value()=="7"
            el("#ep-in").fill("4")
            el("#ep-review").click()
            click("apply-suggestion")
            revision(4)
            assert c.get(url).json()["transcript"][0]["words"]==[{"from":0,"to":2,"start":4,"end":19}]
            click("transcript")
            el("#ed-typography summary").click()
            click("clear-highlights")
            click("apply-suggestion")
            revision(5)
            assert c.get(url).json()["transcript"]==data["transcript"]
            click("undo")
            revision(6)
            el("#ed-range").fill("5")
            check_word("清晨")
            assert not errors,errors
            print("Manual emphasis, exclusive end, instant A/B, refresh, retime, clear and undo passed.")
        except Exception:
            p.screenshot(path=shots/"highlight-error.png")
            print(errors,el("#ed-message").all_text_contents(),el("#ep-note").all_text_contents())
            raise
        finally:
            b.close()


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as d:
        root=Path(d)
        with server(Path(sys.argv[1]).resolve(),root) as (c,base):
            url,original=prepare(root,c,base)
            run(c,base,url,original)

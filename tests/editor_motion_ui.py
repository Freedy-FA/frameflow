"""Browser exercise for editable title motion, chapter drafts and cutaway pairing."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright

from editor_cutaways import footage, pulse_file
from editor_smoke import server
from editor_story import prepare


def run(root, c, base):
    url, project = prepare(root, c, base)
    pool = footage(root, c, base)
    response = c.post(url,json=dict(revision=2,ops=[
        dict(op="mark",clip=1,at=0,text="海面"),dict(op="mark",clip=1,at=60,text="灯塔")]))
    assert response.ok, response.text
    out = Path("target/editor-ui")
    out.mkdir(exist_ok=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium"))
        page = browser.new_page(viewport={"width":1440,"height":940}, locale="zh-CN")
        page.set_default_timeout(15000)
        el = page.locator
        errors = []
        page.on("pageerror",lambda e: errors.append(str(e)))
        page.on("dialog",lambda d:d.accept())
        if os.getenv("EDIT_ASSETS_FROM_SOURCE"):
            for name in ["editor-live.js","editor-voice.js","editor.js","editor.css"]:
                page.route("**/assets/"+name,lambda route:route.fulfill(path=Path("web")/route.request.url.split("/")[-1]))
        page.goto(base+"/#timeline/"+project["id"])

        def live():
            return c.get(url).json()

        def idle(v):
            page.wait_for_function("""v=>document.querySelector('#ed-version')?.textContent.endsWith('v'+v)
                && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""", arg=v)
            assert not errors, errors

        def click(a):
            el('#timeline-editor [data-ed="'+a+'"]:visible').first.click()

        def fit():
            for width in [1440,1024,390,360]:
                page.set_viewport_size({"width":width,"height":940})
                for q in ["#timeline-editor",".ed-inspector","#ed-fields"]:
                    assert el(q).evaluate("e=>e.scrollWidth<=e.clientWidth+2"), (width,q)
            page.set_viewport_size({"width":1440,"height":940})

        try:
            idle(3)
            click("add")
            fit()
            el("#ed-new-title").fill("海上的灯塔")
            el('[data-preset="highlight"]').click()
            idle(4)
            assert live()["timeline"]["layers"][0]["content"]["plate"] == "sun"
            assert el("#ed-letters [data-plate=sun]").inner_text() == "海上的灯塔"
            assert el(".ed-fx-band").count() == 2
            el("[name=fx_enter]").select_option("right")
            el("[name=fx_exit]").select_option("top")
            el("[name=plate]").select_option("ink")
            el("#ed-range").fill("6")
            title = el("#ed-letters [data-stage-layer]")
            assert title.evaluate("e=>Number(e.style.opacity)") == .5
            assert title.evaluate("e=>e.style.marginLeft") == "3%"
            el("#ed-quality").select_option("precise")
            click("try-layer")
            page.wait_for_function("document.querySelector('#ed-range').value==='74'")
            assert live()["revision"] == 4
            el("#ed-range").fill("6")
            el("#ed-props button[type=submit]").click()
            idle(5)
            assert live()["timeline"]["layers"][0]["animation"]["enter"] == "right"
            click("split")
            idle(6)
            assert live()["timeline"]["layers"][1]["animation"]["offset"] == 6
            assert title.evaluate("e=>Number(e.style.opacity)") == .5
            fit()
            el("#ed-quality").select_option("live")
            click("undo")
            idle(7)
            click("add")
            click("chapters")
            el(".ed-plan").wait_for()
            assert el("[data-review]").count() == 2
            el("[data-review]").first.uncheck()
            idle(7)
            click("apply-suggestion")
            idle(8)
            assert [l["start"] for l in live()["timeline"]["layers"]] == [0,60]
            click("undo")
            idle(9)
            print("Title creation, unsaved motion, split, responsive layout, chapters and undo passed",flush=True)
            click("transcript")
            for i in (1,3):
                el(f'[data-sentence="{i}"]').check()
            click("cutaways")
            for m in pool:
                el('[data-pick="'+m["material"]+'"]').click()
            assert el("#ed-footage>div").count() == 3
            assert el("#ed-lines-scope").input_value() == "selected"
            el("#ed-pair").select_option("按台词配画面")
            el("#ed-soft-cut").check()
            fit()
            click("plan-footage")
            el(".ed-match").first.wait_for()
            idle(9)
            assert el(".ed-match").count() == 2
            assert el("[data-swap]").first.input_value() == "1"
            assert el("[data-swap]").last.input_value() == "0"
            el("[data-swap]").first.select_option("2")
            idle(9)
            assert "短于台词" in el(".ed-match").first.inner_text()
            el("[data-review]").first.uncheck()
            idle(9)
            assert el("[data-swap]").first.is_disabled()
            el("[data-review]").first.check()
            idle(9)
            assert el("[data-swap]").first.input_value() == "2"
            el("[data-ed=match-view]").last.click()
            el("#ed-compare").wait_for()
            assert el("#ed-ab-range").input_value() == "60"
            el("#ed-ab-range").fill("70")
            el("#ed-compare .ed-cover img").wait_for()
            page.keyboard.press("a")
            assert el("#ed-compare .ed-cover").count() == 0
            el("#ed-compare .ed-return").click()
            assert live()["revision"] == 9
            fit()
            click("apply-suggestion")
            idle(10)
            current = live()
            assert current["frames"] == 90 and current["transcript"] == project["transcript"]
            assert [l["frames"] for l in current["timeline"]["layers"]] == [75,18,30]
            el("#ed-range").fill("12")
            el("#ed-tracks [data-layer='1']").click()
            assert el("[name=width]").is_disabled()
            el("[name=cover]").uncheck()
            el("[name=width]").fill("35")
            el("#ed-props button[type=submit]").click()
            idle(11)
            assert not live()["timeline"]["layers"][1]["content"].get("cover")
            click("undo")
            idle(12)
            click("undo")
            idle(13)
            assert len(live()["timeline"]["layers"]) == 1
            print("Media picks, speech matching, swap, selective A/B at cue, cover/inset and undo passed")
            el("#ed-range").fill("0")
            el('.ed-cut input[data-file="sound"]').set_input_files(pulse_file(root))
            idle(14)
            el("#ed-gap").select_option("9")
            click("accents")
            el('[data-ed="listen-mark"]').first.wait_for()
            idle(14)
            assert el('[data-ed="listen-mark"]').count()==6
            click("listen-mark")
            page.wait_for_function("document.querySelector('#ed-play').textContent.includes('播放')")
            el(".ed-checklist input").first.uncheck()
            idle(14)
            click("apply-suggestion")
            idle(15)
            assert len(live()["timeline"]["clips"][0]["markers"])==7
            click("cutaways")
            el("#ed-pair").select_option("按标记配画面")
            assert el("#ed-lines-label").is_hidden()
            click("plan-footage")
            el(".ed-match").first.wait_for()
            idle(15)
            assert el(".ed-match").count()==7
            el("[data-swap]").first.select_option("1")
            idle(15)
            click("apply-suggestion")
            idle(16)
            assert len(live()["timeline"]["layers"])==9
            click("undo")
            idle(17)
            assert len(live()["timeline"]["layers"])==2
            print("Music detection, audition, manual marker retention and marked cutaways passed")
        except Exception:
            print("Status", el("#ed-message").text_content(), errors, flush=True)
            page.screenshot(path=out/"motion-error.png")
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        with server(Path(sys.argv[1]).resolve(), root) as (session, origin):
            run(root, session, origin)

"""Optional browser test with Playwright and an isolated local workbench."""
from pathlib import Path
import os
import sys
import tempfile
from playwright.sync_api import sync_playwright
from editor_smoke import fixtures, server


def run(root, base, c):
    with open(root / "source.mp4", "rb") as f:
        task = c.post(base + "/api/import", data={"rights_confirmed": "true", "title": "海岸 · 春日"},
                      files={"file": f}).json()
    with open(root / "still.png", "rb") as f:
        c.post(base + "/api/materials", data={"rights_confirmed": "true"}, files={"file": f}).raise_for_status()
    shots = Path("target/editor-ui")
    shots.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        channel = os.getenv("EDITOR_BROWSER", os.getenv("FRAMEFLOW_BROWSER", "msedge" if os.name == "nt" else "chromium"))
        b = pw.chromium.launch(channel=channel, headless=True)
        p = b.new_page(viewport={"width": 1420, "height": 920}, locale="zh-CN")
        p.set_default_timeout(8500)
        errors = []
        p.on("pageerror", lambda e: (print("pageerror", e), errors.append(str(e))))
        p.on("dialog", lambda d: d.accept())
        p.on("response", lambda r: print("http",r.status,r.url) if r.status >= 400 else None)
        p.goto(base)
        el = p.locator
        button = lambda action: el(f'#timeline-editor [data-ed="{action}"]').first.click()

        def wait(n):
            p.wait_for_function("(n) => document.querySelector('#ed-version')?.textContent.endsWith('v'+n)", arg=n)

        def snap(name):
            p.screenshot(path=shots/(name+".png"))

        def layout(width, height):
            p.set_viewport_size({"width": width, "height": height})
            p.wait_for_function("""() => {
                const box=document.querySelector('#ed-stage').getBoundingClientRect();
                const area=document.querySelector('#ed-screen').getBoundingClientRect();
                return Math.abs(Math.min(area.width, area.height*16/9)-box.width)<2;
            }""")
            assert el(".ed-shell").evaluate("el=>el.scrollWidth<=el.clientWidth+1")
            for name in (".ed-bar", ".ed-player", ".ed-strip", ".ed-inspector .ed-tabs", "#ed-fields"):
                assert el(name).evaluate("el=>el.scrollWidth<=el.clientWidth+1"), (width, name)
            # The player and top actions must remain clickable at their centers.
            for name in ("#ed-play", "[data-ed=deliver]", ".ed-bar [data-ed=close]"):
                assert el(name).evaluate("""el=>{
                    const r=el.getBoundingClientRect();
                    return el.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2));
                }"""), (width, name)

        try:
            el(f'[data-task="{task["id"]}"] [data-action="timeline"]').click()
            wait(1)
            p.wait_for_function("document.querySelector('#ed-wave')?.getContext('2d').getImageData(80,40,1,1).data[3] > 0")
            el('#ed-wave').click()
            assert abs(int(el('#ed-range').input_value())-60) <= 1
            el('#ed-range').fill('60')
            button("split")
            wait(2)
            el('#ed-props [name="caption"]').fill("海风从远处吹来")
            el('#ed-props [name="speed"]').fill("125")
            el('#ed-props [name="animate"]').check()
            el('#ed-props [name="end_zoom"]').fill("140")
            el('#ed-props [name="transition"]').select_option("dissolve")
            el('#ed-props [type="submit"]').click()
            wait(3)
            assert el('#ed-props [name="end_zoom"]').input_value() == "140"
            assert el('#ed-props [name="frames"]').input_value() == "1.6"
            button("append")
            wait(4)
            button("left")
            wait(5)
            assert el(".ed-part").count() == 3
            el(".ed-part").last.click()
            button("pip")
            wait(6)
            button("text")
            wait(7)
            el('#ed-props [name="text"]').fill("风 吹 过 海 岸")
            el('#ed-props [type="submit"]').click()
            wait(8)
            el(".ed-part").last.click()
            snap("desktop")
            button("assistant")
            el("#ed-question").fill("黑白")
            button("suggest")
            el(".ed-plan").wait_for()
            snap("proposal")
            button("audition")
            p.wait_for_function("document.querySelector('#ed-audition video')?.readyState >= 2", timeout=60000)
            snap("audition")
            wait(8)
            button("back-to-plan")
            assert el(".ed-plan").is_visible()
            wait(8)
            button("audition")
            el("#ed-audition[open]").wait_for(timeout=60000)
            button("accept-plan")
            wait(9)
            button("undo")
            wait(10)
            button("redo")
            wait(11)
            el('#ed-range').fill('0')
            el('#ed-quality').select_option('precise')
            button("play")
            button("abort")
            p.wait_for_function("!document.querySelector('#timeline-editor').hasAttribute('aria-busy')")
            assert "已取消" in el("#ed-message").inner_text()
            assert not el("#ed-movie").is_visible()
            button("play")
            p.wait_for_function("document.querySelector('#ed-movie')?.currentTime > .1", timeout=60000)
            button("play")
            snap("playing")
            button("deliver")
            el("#ed-rights").check()
            button("export")
            el("#ed-fields .ed-link").wait_for(timeout=60000)
            snap("exported")
            button("home")
            el(".ed-lobby .ed-lists").wait_for()
            snap("projects")
            button("open")
            wait(11)
            for width, height in ((1420,920),(1280,720),(1024,768),(870,680),(768,1024),(390,850)):
                layout(width,height)
            snap("mobile")
            layout(360,800)
            layout(1420,920)
            button("close")
            el("#timeline-editor").wait_for(state="hidden")
            el(".st-heading [data-editor]").click()
            button("blank")
            wait(1)
            el('[data-file="materials"]').set_input_files(str(root / "source.mp4"))
            wait(2)
            el('#ed-range').fill('60')
            button("split")
            wait(3)
            # A three-cue SRT spans the cut, but the media stays in two shots.
            button("transcript")
            srt = root / "台词.srt"
            srt.write_text("1\n00:00:00,200 --> 00:00:01,000\n第一句\n\n"
                           "2\n00:00:01,500 --> 00:00:02,500\n海风\n吹过\n\n"
                           "3\n00:00:03,000 --> 00:00:04,000\n再见\n", encoding="utf-8-sig")
            el('[data-file="srt"]').set_input_files(str(srt))
            el(".ed-plan").wait_for()
            assert "导入 3 句" in el(".ed-plan").inner_text()
            wait(3)
            button("apply-suggestion")
            wait(4)
            assert el("#ed-lines article").count() == 3
            assert el(".ed-part").count() == 2
            assert el("#ed-tracks [data-line]").count() == 3
            el("#ed-line-search").fill("海风")
            assert el("#ed-lines article").count() == 1
            el('#ed-lines [data-ed="locate-line"]').click()
            assert el("#ed-range").input_value() == "45"
            assert el("#ed-letters").inner_text() == "海风 吹过"
            button("edit-line")
            el("#ed-line-form textarea").fill("海风掠过岩石")
            el('#ed-line-form [name="start"]').fill("1.4")
            el("#ed-line-form [type=submit]").click()
            wait(5)
            assert el("#ed-range").input_value() == "42"
            assert el("#ed-lines [aria-current] span").inner_text() == "海风掠过岩石"
            snap("transcript")
            el('#ed-lines [data-ed="listen-line"][data-line="2"]').click()
            p.wait_for_function("document.querySelector('#ed-movie')?.currentTime > 1.45", timeout=60000)
            p.wait_for_function("document.querySelector('#ed-range').value==='74' && document.querySelector('#ed-movie').paused")
            with p.expect_download() as download:
                button("transcript-srt")
            assert "00:00:01,400 --> 00:00:02,500" in download.value.path().read_text(encoding="utf-8")
            el('#ed-lines [data-ed="edit-line"][data-line="2"]').click()
            button("cut-line")
            el(".ed-plan").wait_for()
            assert "4 → 2.9 秒" in el(".ed-plan").inner_text()
            button("audition")
            el("#ed-audition[open]").wait_for(timeout=60000)
            wait(5)
            button("accept-plan")
            wait(6)
            assert el("#ed-lines article").count() == 2
            assert el("#ed-range").get_attribute("max") == "86"
            button("undo")
            wait(7)
            el('#ed-lines [data-ed="edit-line"][data-line="2"]').click()
            button("clear-line")
            wait(8)
            assert el("#ed-lines article").count() == 2
            assert el("#ed-range").get_attribute("max") == "119"
            el('#ed-range').fill("45")
            button("new-line")
            el("#ed-line-form textarea").fill("第二句")
            el("#ed-line-form [type=submit]").click()
            wait(9)
            assert el("#ed-lines article").count() == 3
            for width, height in ((870, 680), (360, 800), (1420, 920)):
                p.set_viewport_size({"width": width, "height": height})
                for name in (".ed-inspector .ed-tabs", "#ed-fields", "#ed-lines"):
                    assert el(name).evaluate("el=>el.scrollWidth<=el.clientWidth+1"), (width, name)
            button("assistant")
            el("#ed-question").fill("第2句改为 海风归来；剪掉第1句")
            button("suggest")
            el(".ed-plan").wait_for()
            assert "海风归来" in el(".ed-plan").inner_text()
            button("dismiss")
            button("home")
            button("blank")
            wait(1)
            button("append")
            wait(2)
            el('#ed-range').fill('60')
            button("split")
            wait(3)
            button("text")
            wait(4)

            def drag(handle, dx):
                rect = handle.bounding_box()
                x, y = rect["x"] + rect["width"]/2, rect["y"] + rect["height"]/2
                p.mouse.move(x,y)
                p.mouse.down()
                p.mouse.move(x+dx,y,steps=9)
                p.mouse.up()

            # Move a title left by one second and trim the first shot.
            width = el("#ed-tracks").bounding_box()["width"]
            drag(el("#ed-tracks [data-layer]").first, -width/4)
            wait(5)
            assert abs(float(el('#ed-props [name="start"]').input_value()) - 1) < .04
            drag(el(".ed-part").first.locator('[data-trim="left"]'), width/8)
            wait(6)
            assert 1.43 <= float(el('#ed-props [name="frames"]').input_value()) <= 1.5
            el(".ed-part").last.drag_to(el(".ed-part").first)
            wait(7)
            assert el('#ed-props [name="in_frame"]').input_value() == "2"
            button("add")
            button("extract")
            wait(8)
            assert el(".ed-sound [data-layer]").count() == 1
            button("undo")
            wait(9)
            assert el(".ed-sound [data-layer]").count() == 0
            assert el('#ed-props [name="volume"]').input_value() == "100"
            snap("dragged")
            button("close")
            assert not errors, errors
            print("editor UI passed", flush=True)
        except Exception:
            snap("error")
            print("status",el("#ed-message").all_text_contents(),flush=True)
            raise
        finally:
            b.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        target = Path(folder)
        fixtures(target)
        with server(Path(sys.argv[1]).resolve(), target) as (session, origin):
            run(target, origin, session)

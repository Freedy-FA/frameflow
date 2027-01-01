"""Operate the transcript, version and A/B controls against a local server."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright

from editor_story import prepare
from editor_smoke import ff, server


def run(root, c, base):
    url, original = prepare(root, c, base)
    shots = Path("target/editor-ui")
    shots.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as pw:
        sample = root / "mic.wav"
        ff("-f","lavfi","-i","sine=frequency=880:duration=5:sample_rate=48000",sample)
        browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER", "msedge" if os.name == "nt" else "chromium"),
            args=["--use-fake-device-for-media-stream","--use-fake-ui-for-media-stream",
                  "--use-file-for-fake-audio-capture="+str(sample)])
        p = browser.new_page(viewport={"width": 1440, "height": 960}, locale="zh-CN")
        p.set_default_timeout(12000)
        el = p.locator
        errors, renders = [], []
        p.on("pageerror", lambda e: (print(e), errors.append(str(e))))
        p.on("request", lambda r: renders.append(r.url) if r.url.endswith("/preview") else None)
        p.on("dialog", lambda d: d.accept())
        if os.getenv("EDIT_ASSETS_FROM_SOURCE"):
            for f in ["editor-live.js", "editor-voice.js", "editor.js", "editor.css"]:
                p.route("**/assets/"+f, lambda route: route.fulfill(path=Path("web")/route.request.url.split("/")[-1]))
        p.goto(base+"#timeline/"+original["id"])

        def click(a):
            el('#timeline-editor [data-ed="'+a+'"]').first.click()

        def wait(v):
            p.wait_for_function("""v=>document.querySelector('#ed-version')?.textContent.endsWith('v'+v)
                && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""", arg=v)

        def snap(name):
            p.screenshot(path=shots/("story-"+name+".png"))

        def current():
            return c.get(url).json()

        try:
            wait(2)
            el(".ed-part.has-frames.has-peaks").wait_for()
            click("versions")
            el("#ed-version-name").fill("初版")
            el("#ed-save-version button").click()
            wait(3)
            assert current()["versions"][0]["revision"] == 2
            click("transcript")
            click("edit-line")
            el("#ed-line-form textarea").evaluate("e=>e.setSelectionRange(2,2)")
            el("#ed-range").fill("12")
            click("split-line")
            wait(4)
            assert [x["text"] for x in current()["transcript"]][:2] == ["清晨","的海岸"]
            click("edit-line")
            click("merge-lines")
            wait(5)
            assert current()["transcript"] == original["transcript"]
            for i in [1,3]:
                el(f'[data-sentence="{i}"]').check()
            click("assemble")
            el('[data-take="1"]').drag_to(el('[data-take="0"]'))
            assert "灯塔" in el('[data-take="0"]').inner_text()
            click("take-copy")
            el('[data-take="1"] [data-ed=take-down]').click()
            assert "清晨" in el('[data-take="1"]').inner_text()
            click("take-play")
            p.wait_for_function("document.querySelector('#ed-range').value==='89'")
            el("#ed-padding").select_option("0")
            snap("order")
            click("take-plan")
            el(".ed-plan").wait_for()
            click("compare-plan")
            el("#ed-compare").wait_for()
            assert "灯塔" in el("#ed-compare .ed-sub").inner_text()
            el("#ed-ab-range").fill("36")
            assert "清晨" in el("#ed-compare .ed-sub").inner_text()
            p.keyboard.press("a")
            assert "午后" in el("#ed-compare .ed-sub").inner_text()
            assert el("#ed-ab-range").input_value() == "36"
            p.keyboard.press("b")
            el("#ed-ab-play").click()
            p.wait_for_function("Number(document.querySelector('#ed-ab-range').value)>39")
            el("#ed-ab-play").click()
            snap("compare")
            assert current()["revision"] == 5 and not renders
            p.keyboard.press("Escape")
            click("apply-suggestion")
            wait(6)
            assert [l["text"] for l in current()["transcript"]] == ["灯塔亮起来", "清晨的海岸", "灯塔亮起来"]
            click("versions")
            click("compare-version")
            assert "清晨" in el("#ed-compare .ed-sub").inner_text()
            for w,h in [(360,800),(900,660),(1440,960)]:
                p.set_viewport_size({"width": w, "height": h})
                for name in ["#ed-compare",".ed-bar","#ed-fields",".ed-shell"]:
                    assert el(name).evaluate("e=>e.scrollWidth <= e.clientWidth+1"), (name,w)
                assert el("#ed-compare .ed-stage").bounding_box()["width"] > 100
            el(".ed-return").click()
            snap("versions")
            # Live A/B uses no render. Explicit playback must use the old red
            # opening, even though the current edit opens with the blue shot.
            before = current()
            assert not renders
            with p.expect_request("**/preview") as preview:
                click("preview-version")
            assert preview.value.post_data_json == dict(revision=6, saved_revision=2)
            movie = el("#ed-audition video")
            movie.wait_for(timeout=60000)
            assert "v2 · 初版" in el("#ed-audition header").inner_text()
            assert not el("#ed-audition [data-ed=accept-plan]").count()
            movie.evaluate("v=>{v.pause();v.currentTime=0.3}")
            p.wait_for_function("""()=>{const v=document.querySelector('#ed-audition video');
                return !v.seeking && v.readyState>=2 && v.videoWidth===640}""")
            rgb = movie.evaluate("""v=>{
                const c=document.createElement('canvas').getContext('2d');
                c.drawImage(v,0,0);
                return [...c.getImageData(40,40,1,1).data];
            }""")
            assert rgb[0] > 200 and rgb[2] < 50, rgb
            snap("version-preview")
            click("back-to-plan")
            assert not el("#ed-audition").count() and current() == before
            assert renders == [url + "/preview"]
            renders.clear()
            click("restore-version")
            wait(7)
            assert current()["timeline"] == original["timeline"]
            click("undo")
            wait(8)
            assert current()["transcript"][0]["text"] == "灯塔亮起来"
            click("versions")
            before_branch = current()
            with p.expect_request(lambda r: r.url.endswith("/timelines") and r.method == "POST") as fork:
                click("branch-version")
            wait(1)
            assert fork.value.post_data_json == dict(kind="branch", id=original["id"], revision=8, saved_revision=2)
            assert current() == before_branch
            assert "初版" in el("#ed-title").input_value()
            assert len(c.get(base+"/api/studio/timelines").json()) == 2
            copy_url = base + "/api/studio/timelines/" + p.url.split("#timeline/")[1]
            copy = c.get(copy_url).json()
            assert copy["based_on"] == dict(id=original["id"], revision=8, version=2)
            assert copy["transcript"] == original["transcript"] and not copy["versions"]
            click("versions")
            assert el('#ed-fields a[href="#timeline/'+original["id"]+'"]').inner_text() == "打开源工程 ↗"
            click("home")
            el('[data-ed=open][data-id="'+original["id"]+'"]').click()
            wait(8)
            click("versions")
            click("forget-version")
            wait(9)
            assert current()["versions"] == []
            assert c.get(copy_url).json() == copy
            click("assistant")
            el("#ed-question").fill("竖屏；全片模糊背景；全片镜像；全片叠化")
            click("suggest")
            click("apply-suggestion")
            wait(10)
            el("#ed-range").fill("34")
            el(".ed-pass video").wait_for()
            assert el("#ed-raw canvas").is_visible()
            assert el("#ed-raw .ed-face").evaluate("e=>e.style.transform") == "scaleX(-1)"
            opacity = float(el("#ed-raw").evaluate("e=>e.style.opacity"))
            assert .3 < opacity < .4
            el("#ed-range").fill("57")
            assert el(".ed-pass").count()==0
            click("properties")
            el("select[name=fit]").select_option("contain")
            assert not el("#ed-raw canvas").is_visible()
            el("#ed-props [type=submit]").click()
            wait(11)
            assert current()["timeline"]["clips"][1]["fit"] == "contain"
            el("#ed-range").fill("15")
            click("range-in")
            el("#ed-range").fill("49")
            click("range-out")
            click("add")
            click("voice")
            el("[data-rec=start]").click()
            el("[data-rec=stop]").wait_for()
            p.wait_for_function("document.querySelector('#ed-range').value>18")
            assert el("#ed-raw video").evaluate("v=>v.muted")
            el("[data-rec=stop]").click()
            el("#ed-voice audio").wait_for()
            el("[data-rec=close]").click()
            assert current()["revision"] == 11
            click("voice")
            el("[data-rec=start]").click()
            el("#ed-voice audio").wait_for()
            el("[data-rec=save]").click()
            wait(12)
            voice = current()["timeline"]["layers"][0]
            assert voice["start"] == 15 and 20 <= voice["frames"] <= 35, voice
            assert voice["content"]["voice"] and not voice["content"]["repeat"]
            assert el("input[name=duck]").is_disabled()
            click("undo")
            wait(13)
            assert not current()["timeline"]["layers"]
            print("Fake microphone only. Cancel, stop, range limit, voice import and undo passed")
            click("close")
            assert "#timeline" not in p.url
            assert not errors and not renders, (errors,renders)
            print("Live comparisons, real strips, split, merge, drag, replay, versions, undo and branching passed")
        except Exception:
            snap("failure")
            print(el("#ed-version").all_text_contents(),el("#ed-message").all_text_contents())
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        with server(Path(sys.argv[1]).resolve(), root) as (session, origin):
            run(root,session,origin)

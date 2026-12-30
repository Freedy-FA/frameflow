"""Browser coverage of live playback, direct manipulation and selective editing."""
from pathlib import Path
import os
import sys
import tempfile
from playwright.sync_api import sync_playwright
from editor_smoke import fixtures, server
from editor_precision import prepare, shot_fixture


def run(root, base, c):
    url, project, image, music = prepare(root,c,base)
    shot_fixture(root,c,base)
    srt = ("1\n00:00:00,000 --> 00:00:01,000\n清晨的海面\n\n2\n00:00:01,200 --> 00:00:02,000\n海风吹来\n\n"
           "3\n00:00:02,000 --> 00:00:04,000\n灯塔亮了\n")
    ops = [dict(op="import_srt", srt=srt),
           dict(op="layer", item=dict(start=0,frames=120,content=dict(
               kind="sound",media=music,volume=40,repeat=True,duck=True))),
           dict(op="layer", item=dict(start=0,frames=120,content=dict(
               kind="overlay",media=image,x=90,y=10,width=20,opacity=65))),
           dict(op="layer",item=dict(start=0,frames=120,content=dict(
               kind="text",text="海岸",size=68,x=35,y=25)))]
    c.post(url,json={"revision":1,"ops":ops}).raise_for_status()
    shots = Path("target/editor-ui")
    shots.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        channel = os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium")
        b=pw.chromium.launch(channel=channel,headless=True)
        p=b.new_page(viewport={"width":1440,"height":960},locale="zh-CN")
        p.set_default_timeout(6000)
        el=p.locator
        errors=[]
        rendered=[]
        p.on("pageerror",lambda e:(print(str(e)),errors.append(str(e))))
        p.on("request",lambda req:rendered.append(req.url) if req.url==url+"/preview" else None)
        p.on("dialog",lambda d:d.accept())
        if os.getenv("EDIT_ASSETS_FROM_SOURCE"):
            for f in ["editor-live.js","editor.js","editor.css"]:
                p.route("**/assets/"+f,lambda route:route.fulfill(path=Path("web")/route.request.url.split("/")[-1]))
        p.goto(base)

        def click(a):
            el('#timeline-editor [data-ed="'+a+'"]').first.click()

        def wait(version):
            p.wait_for_function("""n=>document.querySelector("#ed-version")?.textContent.endsWith("v"+n)
              &&!document.querySelector("#timeline-editor").hasAttribute("aria-busy")""",arg=version)

        def current():
            return c.get(url).json()["timeline"]

        def seek(n):
            el("#ed-range").fill(str(n))

        def snap(name):
            p.screenshot(path=shots/("precision-"+name+".png"))

        def drag(where,dx,dy):
            where.scroll_into_view_if_needed()
            r=where.bounding_box()
            x,y=r["x"]+r["width"]/2,r["y"]+r["height"]/2
            p.mouse.move(x,y)
            p.mouse.down()
            p.mouse.move(x+dx,y+dy,steps=10)
            p.mouse.up()

        try:
            el(".st-heading [data-editor]").click()
            click("open")
            wait(2)
            assert el("#ed-quality").input_value()=="live"
            click("play")
            p.wait_for_function("document.querySelector('#ed-raw video')?.currentTime>.16")
            p.wait_for_function("Number(document.querySelector('#ed-range').value)>6")
            click("play")
            assert not rendered and el("#ed-raw video").evaluate("e=>e.paused")
            seek(20)
            click("range-in")
            seek(40)
            click("range-out")
            click("range-play")
            p.wait_for_function("document.querySelector('#ed-play').textContent.includes('播放') && document.querySelector('#ed-range').value==='40'")
            click("range-cut")
            assert "3.3 秒" in el(".ed-plan").inner_text()
            wait(2)
            click("apply-suggestion")
            wait(3)
            assert len(current()["layers"])==5
            click("undo")
            wait(4)
            seek(18)
            click("mark")
            el("#ed-mark-name").fill("这里加切点")
            el("#ed-mark-form button[type=submit]").click()
            wait(5)
            assert current()["clips"][0]["markers"][0]["at"]==18
            seek(59)
            click("prev-mark")
            assert el("#ed-range").input_value()=="18"
            click("properties")
            seek(54)
            el("#ed-key-form summary").click()
            el('input[name=key_zoom]').fill("165")
            el('input[name=key_x]').fill("80")
            assert "1.65" in el("#ed-raw video").evaluate("v=>v.style.transform")
            click("save-key")
            wait(6)
            assert current()["clips"][0]["keys"][0]["camera"]["x"]==80
            snap("keys")
            el(".ed-block").first.locator("summary").click()
            el("input[name=grade_brightness]").fill("25")
            el("#ed-props [type=submit]").click()
            wait(7)
            assert current()["clips"][0]["grade"]["brightness"]==25
            drag(el("#ed-letters [data-stage-layer]"),45,40)
            wait(8)
            assert current()["layers"][2]["content"]["x"]>35
            drag(el("#ed-pip [data-stage-layer]"),-53,33)
            wait(9)
            assert current()["layers"][1]["content"]["x"]<90
            click("layer-pin")
            wait(10)
            assert el('[data-ed="delete"]').is_disabled()
            click("layer-toggle")
            wait(11)
            assert el("#ed-pip [data-stage-layer]").count()==0
            click("layer-toggle")
            wait(12)
            click("layer-pin")
            wait(13)
            seek(60)
            click("split")
            wait(14)
            assert current()["layers"][2]["content"]["in_frame"]==60
            drag(el("#ed-tracks [data-layer='2'] [data-edge=left]"),el("#ed-tracks").bounding_box()["width"]/12,0)
            wait(15)
            assert 69<=current()["layers"][2]["content"]["in_frame"]<=71
            click("transcript")
            el("#ed-typography summary").click()
            el('#ed-style-form select').select_option("gold")
            el('#ed-style-form input[name=bottom]').fill("20")
            assert el("#ed-letters .ed-sub-gold").count()==1
            el("#ed-style-form button[type=submit]").click()
            wait(16)
            assert current()["caption_style"]["bottom"]==20
            el("[data-sentence='1']").check()
            el("[data-sentence='3']").check()
            click("cut-lines")
            wait(16)
            assert "0.999" not in el(".ed-plan").inner_text()
            el("[data-review='1']").uncheck()
            p.wait_for_function("document.querySelector('.ed-plan').textContent.includes('已选 1 / 2 项')")
            snap("review")
            click("apply-suggestion")
            wait(17)
            assert sum(c["frames"] for c in current()["clips"])==90
            click("undo")
            wait(18)
            click("transcript")
            el("#ed-line-search").fill("海")
            click("all-lines")
            click("keep-lines")
            assert "1.8 秒" in el(".ed-plan").inner_text()
            click("dismiss")
            click("assistant")
            el("#ed-question").fill("全片去静音")
            click("suggest")
            el(".ed-plan").wait_for()
            click("listen-cut")
            p.wait_for_function("document.querySelector('#ed-play').textContent.includes('播放')")
            assert not rendered
            click("refine")
            el("#ed-question").fill("全片黑白；黑底字幕")
            click("suggest")
            el(".ed-plan").wait_for()
            assert "黑白" in el(".ed-plan").inner_text()
            wait(18)
            snap("draft")
            click("audition")
            p.wait_for_function("document.querySelector('#ed-audition video')?.readyState>=2",timeout=60000)
            click("accept-plan")
            wait(19)
            t=current()
            assert t["caption_style"]["preset"]=="box" and len(t["clips"])==2
            assert all(v["look"]=="mono" for v in t["clips"])
            click("undo")
            wait(20)
            assert current()["caption_style"]["preset"]=="gold"
            click("deliver")
            el("#ed-rights").check()
            with p.expect_download(timeout=60000) as download:
                click("mix")
            assert download.value.suggested_filename.endswith(".m4a") and download.value.path().stat().st_size>30000
            wait(20)
            click("properties")
            old=el(".ed-cut").bounding_box()["height"]
            drag(el("#ed-resize"),0,-50)
            assert el(".ed-cut").bounding_box()["height"]>old+30
            for width,height in [(1440,960),(1280,720),(900,700),(390,850),(360,800)]:
                p.set_viewport_size({"width":width,"height":height})
                for tab in ["assistant","properties","transcript"]:
                    click(tab)
                    for name in [".ed-shell",".ed-bar",".ed-player",".ed-inspector .ed-tabs","#ed-fields"]:
                        assert el(name).evaluate("el=>el.scrollWidth<=el.clientWidth+1"),(name,width,tab)
            assert not errors,errors
            p.set_viewport_size({"width":1440,"height":960})
            click("home")
            click("blank")
            wait(1)
            click("source-range")
            el("#ed-source [name=from]").fill("0.333")
            el("#ed-source [name=to]").fill("2.667")
            el("[data-src=scan]").click()
            el("#ed-shots [value='2']").wait_for()
            el("#ed-shots [value='1']").uncheck()
            snap("scenes")
            el("[data-src=append]").click()
            wait(2)
            assert el("#ed-range").get_attribute("max")=="39" and el(".ed-part").count()==2
            click("undo")
            wait(3)
            click("append")
            wait(4)
            click("assistant")
            el("#ed-question").fill("识别镜头")
            click("suggest")
            el("[data-review='0']").uncheck()
            p.wait_for_function("document.querySelector('.ed-plan').textContent.includes('已选 1 / 2 项')")
            click("apply-suggestion")
            wait(5)
            assert el(".ed-part").count()==2
            click("undo")
            wait(6)
            el("[data-pick]").nth(1).click()
            el("[data-pick]").first.click()
            click("batch-add")
            wait(7)
            assert el(".ed-part").count()==3 and "still" in el(".ed-part").nth(1).inner_text()
            assert not errors,errors
            print("Instant playback, range audition, keyframes, markers, layer drag, trimming, draft refinement, mix and layouts passed")
        except Exception:
            snap("failure")
            print(el("#ed-version").all_text_contents(),el("#ed-message").all_text_contents(),flush=True)
            raise
        finally:
            b.close()


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as folder:
        root=Path(folder)
        fixtures(root)
        with server(Path(sys.argv[1]).resolve(), root) as (session,origin):
            run(root,origin,session)

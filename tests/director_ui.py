"""Isolated browser run covering the director, an actual sample, final MP4 and reopening."""
from pathlib import Path
import os
import sys
import tempfile
from playwright.sync_api import sync_playwright
from editor_smoke import check, server


def exercise(exe, root, shots):
    with server(exe,root) as (c,base), sync_playwright() as pw:
        assert Path(c.get(base+"/api/health").json()["data_dir_absolute"]).resolve()==(root/"剪辑 测试").resolve()
        browser=pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium"))
        p=browser.new_page(viewport={"width":1440,"height":960})
        p.set_default_timeout(12000)
        errors=[]
        p.on("pageerror",lambda e: errors.append(str(e)))
        def offline(r):
            if not r.request.url.startswith((base+"/","blob:")):
                errors.append(r.request.url)
                r.abort()
            else: r.continue_()
        p.route("**/*",offline)
        at=p.locator
        def wait():
            p.wait_for_function("document.querySelector('#di-body')?.inert===false",timeout=150000)
            assert not errors, errors
            assert not at("#di-status[data-error=true]").count(), at("#di-status").text_content()
        def click(action):
            at(f'#director [data-di="{action}"]').click()
            wait()
        def layouts(page):
            for w in [390, 850, 1152, 1440]:
                p.set_viewport_size({"width":w,"height":928})
                assert p.evaluate("document.documentElement.scrollWidth<=innerWidth+1"),(w,page)
                for el in ("#director","#di-body"):
                    assert at(el).evaluate("e=>e.scrollWidth<=e.clientWidth+1"),(w,page,el,at(el).evaluate("e=>[e.scrollWidth,e.clientWidth]"))
                if shots and w in (390,1440):
                    p.screenshot(path=shots/f"{page}-{w}.png")
        try:
            p.goto(base)
            at(".episode-start [data-director]").click()
            wait()
            assert at("[data-style] canvas").count()==15
            layouts("gallery")
            at('[data-mode="A"]').click()
            assert at("[data-style]").count()==10
            at('[data-style="A7"]').click()
            at("#di-source").fill("她举起红色的球。\n她把球抛向空中。")
            click("plan")
            assert at(".di-shot").count()==2
            with p.expect_download() as d: click("prompts")
            text=d.value.path().read_text(encoding="utf8")
            assert text.count("A7 · 橡皮管")==2 and "她把球抛向空中" in text
            assert not c.get(base+"/api/materials").json()["items"]
            click("start")
            at('[data-mode="B"]').click()
            at('[data-style="B2"]').click()
            at("#di-source").fill("他抛出一枚硬币。\n他伸手接住硬币。")
            at('[data-v="seconds"]').fill("3")
            click("plan")
            assert at("[data-v=action]").input_value()=="throw"
            at('[data-v="voice"]').select_option("off")
            layouts("board")
            click("play")
            p.wait_for_function("document.querySelector('[data-v=frame]').value!=='16'")
            click("play")
            at("[data-shot='1']").click()
            assert at("[data-v=action]").input_value()=="catch"
            at("[data-v=prop]").select_option("star")
            at("[data-di=ink]").click()
            box=at(".di-ink canvas").bounding_box()
            p.mouse.move(box["x"]+40,box["y"]+32)
            p.mouse.down()
            p.mouse.move(box["x"]+210,box["y"]+163,steps=14)
            p.mouse.up()
            at("[data-ink=ok]").click()
            assert at("[data-v=prop]").input_value()=="custom"
            at("[data-v=label]").fill("试一试")
            p.reload()
            at(".sidebar [data-director]").click()
            wait()
            assert at("[data-v=label]").input_value()=="试一试"
            assert at("[data-v=prop]").input_value()=="custom"
            click("sample")
            movie=at("#di-movie")
            p.wait_for_function("document.querySelector('#di-movie').readyState>=2")
            assert abs(movie.evaluate("e=>e.duration")-3)<.1
            assert not c.get(base+"/api/materials").json()["items"]
            assert not c.get(base+"/api/studio/timelines").json()
            at("[data-v=prop]").select_option("coin")
            at("[data-v=approved]").check()
            click("render")
            at("#di-download").wait_for(timeout=120000)
            assert len(c.get(base+"/api/materials").json()["items"])==2
            assert len(c.get(base+"/api/studio/timelines").json())==1
            layouts("film")
            url=at("#di-final").get_attribute("src")
            video=root/"director.mp4"
            assert url.startswith("/api/tasks/")
            video.write_bytes(c.get(base+url).content)
            check(video,90,(1080,1920),True)
            p.wait_for_function("document.querySelector('#di-cover').getContext('2d').getImageData(20,20,1,1).data[3]>0")
            with p.expect_download() as d: click("cover")
            assert d.value.path().read_bytes()[:4]==b"\x89PNG"
            click("board")
            at("[data-v=action]").select_option("wave")
            assert not at("[data-v=approved]").is_checked()
            at("[data-v=approved]").check()
            click("render")
            at("#di-download").wait_for(timeout=120000)
            assert len(c.get(base+"/api/materials").json()["items"])==3
            at("[data-di=timeline]").click()
            at("#ed-version").wait_for()
            assert at(".ed-part").count()==2
            assert not errors,errors
            print("PASS: director gallery, both routes, draft reopen, sample, export, cover and single-shot replacement")
        except Exception:
            print(errors,at("#di-status").all_text_contents())
            if shots: p.screenshot(path=shots/"failure.png")
            raise
        finally:
            browser.close()


if __name__=="__main__":
    out=Path(sys.argv[2]).resolve() if len(sys.argv)>2 else None
    if out:out.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory() as folder:
        exercise(Path(sys.argv[1]).resolve(),Path(folder),out)

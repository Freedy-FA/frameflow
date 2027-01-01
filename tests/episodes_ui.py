"""Drive both next-episode entry points and check real saved state, including reload."""
from pathlib import Path
import os
import sys
import tempfile
import zipfile

from playwright.sync_api import sync_playwright
from editor_smoke import fixtures, server
from editor_precision import shot_fixture
from episodes import previous, SCRIPT, post


def run(root,c,base):
    before, old, img, video=previous(root,c,base)
    shot_fixture(root,c,base)
    (root/"new.srt").write_text(SCRIPT,encoding="utf-8")
    shots=Path("target/episode-ui")
    shots.mkdir(parents=True,exist_ok=True)
    with sync_playwright() as pw:
        browser=pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium"))
        page=browser.new_page(locale="zh-CN",viewport={"width":1440,"height":960})
        page.set_default_timeout(11000)
        el=page.locator
        errors=[]
        page.on("console",lambda m: print(m.text[:500]) if m.type=="error" else None)
        page.on("pageerror",lambda e: (errors.append(str(e)),print(e)))
        page.on("dialog",lambda d: d.accept("全新栏目") if d.type=="prompt" else d.accept())
        page.on("response",lambda r: print("HTTP",r.status,r.url) if r.status>=400 else None)
        def intercept(route):
            path=route.request.url
            if path.startswith("blob:") or (path.startswith(base+"/") and not path.endswith(("/style","/plan","/generate","/dispatch"))):
                route.continue_()
            else:
                errors.append(path)
                route.abort()
        page.route("**/*",intercept)

        def snap(name,selector=None):
            page.screenshot(path=shots/(name+".png"))
            if selector:
                assert el(selector).evaluate("el=>el.scrollWidth<=el.clientWidth+1"), (name,selector)
        def width(w):
            page.set_viewport_size({"width":w,"height":960})
        def version(n):
            page.wait_for_function("""n=>document.querySelector('#ed-version')?.textContent.endsWith('v'+n)
                && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""",arg=n)
        def button(a):
            el('#timeline-editor [data-ed="'+a+'"]').first.click()
        def active():
            return c.get(base+"/api/studio/timelines/"+page.url.split("/")[-1]).json()
        def draft():
            return page.evaluate("JSON.parse(localStorage.getItem('frameflow.studio.v1'))")
        def saved():
            page.wait_for_function("document.querySelector('#draft-state').textContent.includes('已保存')")
        try:
            if os.getenv("EP_SOURCE"):
                for name in ("app.js","episodes.js","reuse.js","studio.js","editor.js","drafts.js","editor-live.js","studio.css","editor.css"):
                    page.route("**/assets/"+name,lambda route:route.fulfill(path=Path("web")/route.request.url.split("/")[-1]))
            page.goto(base)
            el("[data-bind=rights]").wait_for()
            page.wait_for_function("!document.querySelector('#editor-check').innerText.startsWith('正在')")
            snap("home","body")
            width(390)
            snap("mobile","body")
            width(1440)
            count=len(c.get(base+"/api/studio/timelines").json())
            el("[data-start=episode]").click()
            el("#ep-base").select_option(old["id"])
            el("#ep-version").select_option("1")
            assert not el("#ep-guide").is_checked()
            el("#ep-guide").check()
            el("#ep-title").fill("本期窗边更亮")
            el("#ep-video").select_option("task/"+video["task"])
            el("#ep-srt").set_input_files(root/"new.srt")
            el("#ep-rights").check()
            el("#ep-submit").click()
            el("#ep-summary").wait_for()
            assert "3 句" in el("#ep-summary").inner_text()
            assert "栖木青单 → 栖木清单" in el("#ep-summary").inner_text()
            assert "new.srt" in el("#ep-summary").inner_text()
            assert "1 处待配画" in el("#ep-summary").inner_text()
            assert len(c.get(base+"/api/studio/timelines").json())==count
            snap("review","#new-episode")
            width(390)
            snap("mobile-review","#new-episode")
            assert el("#ep-summary h3").evaluate("el=>el.getBoundingClientRect().top>=0 && el.getBoundingClientRect().bottom<innerHeight")
            el("#ep-back").click()
            assert el("#ep-srt").input_value().endswith("new.srt")
            assert el("#ep-rights").is_checked() and el("#ep-guide").is_checked()
            el("#ep-submit").click()
            el("#ep-summary").wait_for()
            width(1440)
            el("#ep-submit").click()
            version(1)
            page.wait_for_url("**/#timeline/*")
            assert "打开失败" not in el("#ed-message").inner_text(),el("#ed-message").inner_text()
            assert active()["based_on"]["version"]==1,active()["based_on"]
            assert el("#ed-lines article").count()==3
            assert el("#ed-aspect").input_value()=="square"
            assert el("[data-ed=evidence][data-line='1']").inner_text()=="待配画"
            snap("new-cut","#ed-fields")
            el("#ed-terms summary").click()
            button("proof")
            assert "打开栖木青单 → 打开栖木清单" in el(".ed-plan").inner_text()
            button("apply-suggestion")
            version(2)
            assert active()["transcript"][0]["text"]=="打开栖木清单"
            button("source-range")
            el("#ed-source [name=from]").fill("2")
            el("#ed-source [name=to]").fill("3")
            el(".ed-excerpt summary").click()
            el("#excerpt-note").fill("拉上窗帘")
            el("[data-excerpt=save]").click()
            el("[data-excerpt=seek]").wait_for()
            snap("timecode","#ed-source")
            el("[data-src=close]").click()
            el("[data-ed=evidence][data-line='2']").click()
            el("#ep-evidence video").wait_for()
            snap("evidence","#ep-evidence")
            assert "2 s – 3 s" in el(".ep-options").inner_text()
            el("[data-use]").click()
            el(".ed-plan").wait_for()
            button("compare-plan")
            el("#ed-compare .ed-return").click()
            button("apply-suggestion")
            version(3)
            layer=active()["timeline"]["layers"][0]
            assert layer["start"]==30 and layer["content"]["in_frame"]==60
            el("[data-ed=evidence][data-line='3']").click()
            el("[data-todo]").click()
            version(4)
            button("deliver")
            assert "待补拍" in el(".ed-preflight").inner_text()
            el("#ed-fields details summary").click()
            el("#ed-copy [name=description]").fill("本期的说明")
            el("#ed-copy [name=tags]").fill("本期,记录")
            el("#ed-copy button").click()
            version(5)
            snap("check","#ed-fields")
            assert active()["timeline"]["tags"]==["本期","记录"]
            button("versions")
            el("#ed-version-name").fill("核对版")
            el("#ed-save-version button").click()
            version(6)
            button("episode-version")
            el("#ep-intro").wait_for()
            assert el("#ep-version").input_value()=="5"
            assert el("#ep-title").input_value()==""
            el("#ep-aspect").select_option("vertical")
            el("#ep-pacing").select_option("sentences")
            el("#ep-intro").select_option("1")
            el("#ep-sound").check()
            el("#ep-terms").uncheck()
            el("#ep-save-start summary").click()
            el("#ep-start-name").fill("每周开场")
            el("#ep-pin").click()
            el("#ep-favorite option").nth(1).wait_for(state="attached")
            el("#ep-close").click()
            button("deliver")
            assert el(".ed-preflight [data-line='3']").count()==1
            el(".ed-preflight [data-line='3']").click()
            el("#ep-evidence [data-todo]").click()
            version(7)
            el("[data-ed=evidence][data-line='1']").click()
            el("#ep-evidence [data-skip]").click()
            version(8)
            # Clearing a paired shot should leave the main voice and the other lines intact.
            el("[data-ed=evidence][data-line='2']").click()
            el("#ep-evidence [data-clear]").click()
            button("apply-suggestion")
            version(9)
            assert not active()["timeline"]["layers"]
            button("undo")
            version(10)
            assert active()["timeline"]["layers"]==[layer]
            button("deliver")
            el('[name=extra-aspect][value=vertical]').check()
            el("#ed-rights").check()
            button("export")
            el("#ed-fields .ed-export-row .ed-link").nth(1).wait_for(timeout=90000)
            assert active()["revision"]==10 and active()["timeline"]["aspect"]=="square"
            assert "方形" in el(".ed-export-row .ed-link").nth(0).get_attribute("download")
            assert "竖屏" in el(".ed-export-row .ed-link").nth(1).get_attribute("download")
            # Never save another selection or a bundle containing unrequested originals.
            grouped=el(".ed-all-exports [data-handoff=zip]")
            ids=grouped.get_attribute("data-job")
            unexpected=[]
            def record_download(download):
                unexpected.append(download)
            page.on("download",record_download)
            for mime, jobs, sources in [("text/html",ids,"false"),("application/zip",ids.split(",")[0],"false"),
                                       ("application/zip",ids,"true")]:
                headers={"Content-Type":mime,"X-Frameflow-Handoff-Tasks":jobs,"X-Frameflow-Include-Sources":sources}
                page.route("**/edits/handoff.zip", lambda route: route.fulfill(headers=headers,body=b"wrong"), times=1)
                with page.expect_response(lambda r:r.url.endswith("/edits/handoff.zip")):
                    grouped.click()
                el(".ed-all-exports [data-handoff=zip]:enabled").wait_for()
                assert not unexpected and "交接文件与所选任务" in el("#ed-message").inner_text()
            page.remove_listener("download",record_download)
            with page.expect_download() as all_files:
                grouped.click()
            assert "方形、竖屏.zip" in all_files.value.suggested_filename
            with zipfile.ZipFile(all_files.value.path()) as z:
                assert z.testzip() is None and len(z.namelist())==14
                assert z.read("square/subtitles.srt")==z.read("vertical/subtitles.srt")
            el(".ed-export-row summary").nth(1).click()
            with page.expect_download() as event:
                el('.ed-export-row [data-handoff="subtitles.srt"]').nth(1).click()
            assert "栖木清单" in event.value.path().read_text(encoding="utf-8-sig")
            assert "竖屏" in event.value.suggested_filename
            snap("two-exports","#ed-fields")
            task=el(".ed-export-row [data-ed=to-task]").nth(1).get_attribute("data-id")
            old_url=base+"/api/studio/timelines/"+active()["id"]
            button("close")
            el(f'[data-task="{task}"] .ed-handoff summary').click()
            with page.expect_download() as one:
                el(f'[data-task="{task}"] [data-handoff=zip]').click()
            with zipfile.ZipFile(one.value.path()) as z:
                assert z.testzip() is None and len(z.namelist())==7
                assert z.read("vertical/subtitles.srt")==event.value.path().read_bytes()
            with page.expect_download() as portable:
                el(f'[data-task="{task}"] [data-handoff=portable]').click()
            with zipfile.ZipFile(portable.value.path()) as z:
                assert z.testzip() is None and any(n.startswith("sources/") for n in z.namelist())
            el(f'[data-task="{task}"] [data-action=next-episode]').click()
            el("#ep-intro").wait_for()
            assert el("#ep-base").input_value()=="export/"+task
            assert el("#ep-aspect").input_value()=="vertical"
            assert el("#ep-title").input_value()==""
            el("#ep-close").click()
            # A wide layer starting at the second sentence but continuing
            # into the next may never be replaced or erased as one shot.
            cross=dict(layer,frames=45,content=dict(layer["content"],media=img,in_frame=0))
            post(c,old_url,revision=10,ops=[dict(op="layer",index=1,item=cross)])
            page.goto(base+"/#timeline/"+old_url.split("/")[-1])
            version(11)
            button("transcript")
            el("[data-ed=evidence][data-line='2']").click()
            assert el("#ep-evidence [data-use]").is_disabled()
            assert not el("#ep-evidence [data-clear]").count()
            el("#ep-evidence [data-close]").first.click()
            button("close")
            # Change the source in another client after review. Refreshing the
            # source must keep the new files and never silently create a cut.
            el("[data-start=episode]").click()
            el("#ep-base").select_option(old_url.split("/")[-1])
            el("#ep-title").fill("本期另存练习")
            el("#ep-srt").set_input_files(root/"new.srt")
            el("#ep-rights").check()
            el("#ep-submit").click()
            el("#ep-summary").wait_for()
            post(c,old_url,revision=11,ops=[dict(op="canvas",aspect="landscape")])
            el("#ep-submit").click()
            el("#ep-refresh").click()
            el("#ep-intro").wait_for()
            assert el("#ep-aspect").input_value()=="landscape"
            assert el("#ep-srt").input_value().endswith("new.srt")
            assert el("#ep-title").input_value()=="本期另存练习"
            assert len(c.get(base+"/api/studio/timelines").json())==count+1
            # A named version survives unrelated changes. Only settings may be reused.
            el("#ep-favorite").select_option(index=1)
            page.wait_for_function("()=>document.querySelector('#ep-version').value==='5'")
            assert el("#ep-srt").input_value().endswith("new.srt") and el("#ep-rights").is_checked()
            assert el("#ep-title").input_value()=="本期另存练习"
            assert el("#ep-pacing").input_value()=="sentences" and el("#ep-intro").input_value()=="1"
            assert not el("#ep-terms").is_checked() and not el("#ep-sound").is_checked()
            assert el("#ep-aspect").input_value()=="vertical"
            el("#ep-submit").click()
            el("#ep-summary").wait_for()
            assert "核对版" in el("#ep-summary").inner_text()
            el("#ep-back").click()
            post(c,old_url,revision=12,version=dict(action="forget",revision=5))
            el("#ep-submit").click()
            el("#ep-refresh").click()
            el("#new-episode [role=status]").filter(has_text="已移除").wait_for()
            assert el("#ep-submit").is_disabled()
            assert el("#ep-srt").input_value().endswith("new.srt") and el("#ep-title").input_value()=="本期另存练习"
            el("#ep-remove").click()
            el("#ep-starts").wait_for(state="hidden")
            assert c.get(old_url).json()["revision"]==13
            el("#ep-close").click()
            assert c.get(before).json()==old
            el("[data-start=example]").click()
            el("#st-audition [data-dismiss]").first.click()
            el("[data-scene=line]").nth(3).fill("上期结论")
            saved()
            initial=draft()
            # Hold a write until the author has already reverted the field.
            # The earlier request must not become the final saved value.
            pending=[]
            def hold_one(route):
                pending.append(route)
            page.route("**/api/studio/drafts",hold_one,times=1)
            line=el("[data-scene=line]").nth(3)
            with page.expect_request("**/api/studio/drafts"):
                line.fill("临时输入")
            line.fill("上期结论")
            pending[0].continue_()
            saved()
            assert c.get(base+"/api/studio/drafts/"+initial["draft"]["id"]).json()["data"]["plan"]==initial["plan"]
            el("#st-steps [data-step='1']").click()
            el("[data-bind=aspect]").select_option("square")
            saved()
            page.reload()
            el("[data-st=resume]").click()
            assert draft()["plan"]==initial["plan"] and draft()["aspect"]=="square"
            el("#draft-library").click()
            el(".draft-list article").first.wait_for()
            el("#st-drafts [name=version]").fill("七镜定稿")
            el("#st-drafts button[type=submit]").click()
            el(".draft-list article").filter(has_text="七镜定稿").wait_for()
            snap("drafts","#st-drafts")
            el("#st-drafts [data-dismiss]").click()
            el("#st-steps [data-step='1']").click()
            el("[data-bind=topic]").fill("测试分支")
            saved()
            assert draft()["draft"]["id"]!=initial["draft"]["id"]
            el("[data-st=resume]").click()
            el("[data-st=next-board]").click()
            page.wait_for_function("document.querySelector('[data-bind=title]')?.value==='全新栏目'")
            saved()
            new=draft()
            assert new["aspect"]=="square" and len(new["plan"]["scenes"])==7
            assert all(not s["line"] and not s["material_id"] for s in new["plan"]["scenes"])
            assert "上期结论" not in str(new)
            for i,scene in enumerate(initial["plan"]["scenes"]):
                el("[data-scene=material_id]").nth(i).select_option(scene["material_id"])
                el("[data-scene=seconds]").nth(i).fill("0.3")
            el("[data-bind=subtitles]").uncheck()
            el("#st-final-rights").check()
            with page.expect_response("**/api/studio/produce") as submission:
                el("[data-st=produce]").click()
            result=submission.value.json()
            assert result["production"]["local_only"] and result["production"]["level"]=="episode",result
            assert not result.get("deliveries")
            el(".st-finish video").wait_for(timeout=60000)
            page.evaluate("localStorage.clear()")
            page.reload()
            el("[data-bind=rights]").wait_for()
            el("#draft-library").click()
            el(".draft-list article").filter(has_text="七镜定稿").locator("[data-do=restore]").click()
            el("[data-scene=line]").first.wait_for()
            assert draft()["plan"]==initial["plan"]
            # Relinking from the library creates one persistent project. A
            # refresh must reopen that project, never re-import its sources.
            archive=c.post(base+"/api/studio/edits/handoff.zip",json=dict(tasks=[task],include_sources=True))
            assert archive.ok,archive.text[:200]
            package=root/"交接测试.zip"
            package.write_bytes(archive.content)
            page.goto(base+"/#timeline")
            el('[data-file="relink"]').set_input_files(package)
            version(1)
            linked=active()
            assert page.url==base+"/#timeline/"+linked["id"]
            library=base+"/api/studio/timelines"
            count=len(c.get(library).json())
            page.reload()
            version(1)
            assert active()==linked and len(c.get(library).json())==count
            button("home")
            page.wait_for_url("**/#timeline")
            el('[data-ed="open"][data-id="'+linked["id"]+'"]').click()
            version(1)
            assert active()==linked
            assert not errors,errors
            print("PASS: reconnected ZIP survives reload, project list and reopen")
            print("PASS: 390/1440, versions, proofread, guides, overlay conflicts, two canvases, frozen SRT, late save, recovery")
        except Exception:
            snap("error")
            print("DRAFT STATUS",el("#st-drafts").inner_text()[:500],c.get(base+"/api/studio/drafts").json()[:3])
            for q in ["#ed-message","#st-status","#ep-evidence [role=status]","#new-episode [role=status]","#st-drafts [role=status]"]:
                print(q,el(q).all_text_contents())
            raise
        finally:
            browser.close()


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as d:
        root=Path(d)
        fixtures(root)
        with server(Path(sys.argv[1]).resolve(),root) as (c,base):
            run(root,c,base)

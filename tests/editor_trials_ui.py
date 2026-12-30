"""Exercise a provisional edit in a browser and after reopening the project."""
import os
import sys
import tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright
from editor_smoke import server
from editor_story import prepare


def exercise(root, exe):
    with server(exe, root) as (c, base), sync_playwright() as pw:
        url, original = prepare(root, c, base)
        channel = os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium")
        browser = pw.chromium.launch(channel=channel)
        page = browser.new_page(viewport={"width":1440,"height":955}, locale="zh-CN")
        page.set_default_timeout(8000)
        errors, requests = [], []
        page.on("pageerror",lambda e:errors.append(str(e)))
        page.on("request",lambda r:requests.append(r.post_data_json) if r.url==url+"/suggest" else None)
        page.on("dialog",lambda d:d.accept())
        el = page.locator
        def click(action):
            el('[data-ed="'+action+'"]:visible').first.click()
            idle()
        def idle():
            page.wait_for_function("!!document.querySelector('#ed-version') && !document.querySelector('#timeline-editor[aria-busy]')")
        def layout(width, tag):
            page.set_viewport_size({"width":width,"height":900})
            page.wait_for_timeout(180)
            for selector in ["#timeline-editor","#ed-fields"]:
                assert el(selector).evaluate("e=>e.scrollWidth<=e.clientWidth+2"),selector
            shots=Path("target/editor-ui")
            shots.mkdir(exist_ok=True,parents=True)
            page.screenshot(path=shots/("trials-"+tag+".png"))
        try:
            page.goto(base+"/#timeline/"+original["id"])
            idle()
            click("assistant")
            el(".ed-dialogue-tools summary").click()
            el("#ed-duration").fill("2")
            el("#ed-keyword").fill("灯塔")
            click("dialogue-prompt")
            assert el("#ed-question").input_value()=="压缩到2秒，必留「灯塔」"
            click("suggest")
            assert el("[data-review]:checked").count()==2
            assert el("[data-review='0']").is_checked() and el("[data-review='2']").is_checked()
            click("trial-listen")
            assert el(".ed-plan").is_visible()
            page.wait_for_function("document.querySelector('#ed-play').textContent.includes('播放')")
            el("[data-review='0']").uncheck()
            idle()
            assert "→ 1 秒" in el(".ed-plan").inner_text()
            el("[data-review='1']").check()
            idle()
            assert "→ 2 秒" in el(".ed-plan").inner_text()
            layout(1440,"short")
            click("refine")
            el("#ed-question").fill("把「灯塔」这句放到片头")
            click("suggest")
            assert requests[-1]["prior"][0]["lines"]==[2,3]
            assert "片头" in el(".ed-plan").inner_text()
            el(".ed-save-trial summary").click()
            el("#ed-trial-name").fill("灯塔放前面 <海边>")
            el("#ed-trial-form button").click()
            idle()
            assert c.get(url).json()==original
            page.reload()
            idle()
            click("assistant")
            click("trials")
            assert el("[data-trial]").count()==1
            assert "<海边>" in el("[data-trial]").inner_text()
            layout(360,"phone")
            click("trial-compare")
            assert el("#ed-compare [data-side='1']").get_attribute("aria-pressed")=="true"
            assert "灯塔" in el("#ed-compare .ed-letters").inner_text()
            page.keyboard.press("a")
            assert "灯塔" in el("#ed-compare .ed-letters").inner_text()
            assert el("#ed-ab-range").input_value()=="60"
            el("#ec-next").click()
            assert el("#ed-ab-range").input_value()=="30"
            page.keyboard.press("b")
            assert "午后" in el("#ed-compare .ed-letters").inner_text()
            page.keyboard.press("Escape")
            click("trial-resume")
            assert el("#ed-engine").input_value()=="local" and not el("#ed-consent").count()
            assert "2 轮" in el(".ed-rounds").inner_text()
            el(".ed-rounds summary").click()
            click("return-round")
            assert el("[data-review='1']").is_checked() and el("[data-review='2']").is_checked()
            assert not el("[data-review='0']").is_checked()
            assert len(requests)==2
            click("trials")
            click("trial-resume")
            click("refine")
            el("#ed-question").fill("金色字幕")
            click("suggest")
            assert len(requests)==3 and len(requests[-1]["prior"])==2
            assert "金色描边" in el(".ed-plan").inner_text()
            layout(1440,"rounds")
            click("apply-suggestion")
            current=c.get(url).json()
            assert current["frames"]==60 and current["transcript"][0]["text"]=="灯塔亮起来"
            assert current["timeline"]["caption_style"]["preset"]=="gold"
            click("trials")
            assert el("[data-ed=trial-resume]").is_disabled()
            click("trial-branch")
            assert el("#ed-title").input_value().startswith("灯塔放前面")
            assert c.get(url).json()==current
            page.reload()
            idle()
            assert el("#ed-title").input_value().startswith("灯塔放前面")
            page.goto(base+"/#timeline/"+original["id"])
            page.reload()
            idle()
            click("undo")
            assert c.get(url).json()["timeline"]==original["timeline"]
            click("assistant")
            click("trials")
            assert el("[data-ed=trial-resume]").is_enabled()
            click("trial-delete")
            assert not el("[data-trial]").count()
            before=c.get(url).json()
            def save(name,ops):
                r=c.post(url+"/trials",json=dict(revision=before["revision"],name=name,ops=ops,
                    rounds=[dict(prompt="对比回放",end=len(ops))]))
                assert r.ok,r.text
                return r.json()["id"]
            a=save("长版<海岸>"+"灯塔"*25,[dict(op="assemble",lines=[3,1,3])])
            b=save("短版",[dict(op="assemble",lines=[2,3]),dict(op="edit_line",line=2,text="灯塔发光")])
            click("assistant")
            click("trials")
            assert el("#ed-trial-a").input_value()==a and el("#ed-trial-b").input_value()==b
            el("#ed-trial-a").select_option(b)
            assert el("#ed-trial-b").input_value()==a
            el("#ed-trial-b").select_option(b)
            click("trial-pair")
            assert "长版<海岸>" in el(".ed-switch [data-side='0']").inner_text()
            assert "共有 1 · 仅 A 2 · 仅 B 1" in el(".ed-paired-lines").inner_text()
            assert "字词不同" in el(".ed-paired-lines article").nth(2).inner_text()
            assert "第 2 次" in el(".ed-paired-lines article").nth(3).inner_text()
            for w in [1440,360]:
                layout(w,"pair-"+str(w))
                for sel in ["#ed-compare",".ed-paired-lines>div"]:
                    assert el(sel).evaluate("e=>e.scrollWidth<=e.clientWidth+2 && e.clientHeight>90"),sel
            def position(side,at,text):
                assert el(f".ed-switch [data-side='{side}']").get_attribute("aria-pressed")=="true"
                assert el("#ed-ab-range").input_value()==str(at)
                assert text in el("#ed-compare .ed-letters").inner_text()
            position(0,0,"灯塔亮起来")
            page.keyboard.press("b")
            position(1,30,"灯塔发光")
            page.keyboard.press("a")
            position(0,0,"灯塔亮起来")
            el("[data-row='0'][data-track='0']").click()
            position(0,30,"清晨")
            el("[data-row='1'][data-track='1']").click()
            position(1,0,"午后")
            el("[data-row='3'][data-track='0']").click()
            position(0,60,"灯塔亮起来")
            el("#ed-ab-range").fill("15")
            page.keyboard.press("b")
            position(1,30,"灯塔发光")
            el("#ed-ab-play").click()
            page.wait_for_function("document.querySelector('#ed-ab-range').valueAsNumber>32")
            el(".ed-pair-resume").click()
            idle()
            assert "短版" in el(".ed-plan").inner_text() and c.get(url).json()==before
            click("apply-suggestion")
            current=c.get(url).json()
            assert current["transcript"][1]["text"]=="灯塔发光"
            changed=c.post(url+"/trials",json=dict(revision=current["revision"],name="改后",
                ops=[dict(op="assemble",lines=[1])],rounds=[dict(prompt="首句",end=1)]))
            assert changed.ok,changed.text
            click("trials")
            click("trial-pair")
            assert "剪前版本不同" in el("#ed-compare").inner_text() and not el(".ed-paired-lines").count()
            el("#ed-ab-range").fill("13")
            page.keyboard.press("b")
            position(1,13,"午后")
            assert el(".ed-pair-resume").is_enabled()
            page.keyboard.press("a")
            assert el(".ed-pair-resume").is_disabled()
            page.keyboard.press("Escape")
            el("#ed-trial-a").select_option(a)
            el("#ed-trial-b").select_option(b)
            click("trial-pair")
            assert el(".ed-pair-resume").is_disabled() and el(".ed-paired-lines").is_visible()
            el(".ed-pair-branch").click()
            idle()
            assert el("#ed-title").input_value().startswith("长版") and c.get(url).json()==current
            print("Direct A/B comparison, repeated and unique lines, seek, playback, resume and safe copy passed")
            assert not errors, errors
            print("Browser: 3 turns, optional lines, audition, restart, A/B, step back, fork, stale guard, undo, 360/1440 passed")
        except Exception:
            print(errors,el("#ed-message,.ed-plan").all_text_contents())
            raise
        finally:
            browser.close()


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as folder:
        exercise(Path(folder),Path(sys.argv[1]).resolve())

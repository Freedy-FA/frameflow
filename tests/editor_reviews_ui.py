"""Draw notes on the composed frame and paste a snapshot after its source changes."""
from pathlib import Path
import os
import sys
import tempfile

from playwright.sync_api import sync_playwright

from editor_precision import prepare
from editor_smoke import fixtures, server


def run(root, exe):
    with server(exe, root) as (client, base), sync_playwright() as pw:
        url, project, _, _ = prepare(root, client, base)
        camera = dict(x=75, y=30, zoom=175)
        ops = [dict(op="split", clip=1, at=80), dict(op="keyframe", clip=1, at=40, camera=camera)]
        client.post(url, json=dict(revision=1, ops=ops)).raise_for_status()
        channel = os.getenv("FRAMEFLOW_BROWSER", "msedge" if os.name == "nt" else "chromium")
        browser = pw.chromium.launch(channel=channel, headless=True)
        page = browser.new_page(viewport=dict(width=1440, height=960), locale="zh-CN")
        page.set_default_timeout(8000)
        errors = []
        page.on("pageerror", lambda err: errors.append(str(err)))
        page.on("dialog", lambda dialog: dialog.accept())
        # Never modify the operator's clipboard during a test.
        page.add_init_script("""Object.defineProperty(navigator,'clipboard',{value:{
            writeText:async value=>{window.copied=value}
        }})""")
        el = page.locator
        shots = Path("target/editor-ui")
        shots.mkdir(parents=True, exist_ok=True)

        def screenshot(name):
            page.screenshot(path=shots / ("reviews-" + name + ".png"))

        def wait(version):
            page.wait_for_function("""n=>document.querySelector("#ed-version")?.textContent.endsWith("v"+n)
              &&!document.querySelector("#timeline-editor").hasAttribute("aria-busy")""", arg=version)

        def click(key):
            el(f'#timeline-editor [data-ed="{key}"]').first.click()

        def review(key):
            el(f'#ed-reviews [data-er="{key}"]').click()

        def seek(frame):
            el("#ed-range").fill(str(frame))

        def state():
            return client.get(url).json()

        def notes():
            return client.get(url + "?view=reviews").json()["items"]

        try:
            page.goto(base + "/#timeline/" + project["id"])
            wait(2)
            seek(10)
            click("range-in")
            seek(50)
            click("range-out")
            click("reviews")
            assert el(".er-time").inner_text() == "00:00:10 – 00:01:20"
            review("scope")
            assert el(".er-time").inner_text() == "00:01:20"
            review("scope")
            review("capture")
            page.wait_for_function("document.querySelector('.er-frame img')?.naturalWidth===640", timeout=60000)
            bounds = el(".er-frame img").bounding_box()
            for x, y in [(.75, .8), (.25, .3)]:
                page.mouse.move(bounds["x"] + bounds["width"] * x, bounds["y"] + bounds["height"] * y)
                if x == .75:
                    page.mouse.down()
            page.mouse.up()
            assert el(".er-rect").is_visible()
            text = "检查 <b>灯塔</b> 是否挡住字幕"
            el("#er-note").fill(text)
            screenshot("draw")
            review("save")
            wait(3)
            assert el(".er-note").inner_text() == text and not el(".er-note b").count()
            row = notes()[0]
            assert (row["start"], row["end"]) == (10, 51)
            review("copy")
            prompt = page.evaluate("window.copied")
            assert project["id"] in prompt and row["id"] in prompt and text not in prompt
            assert "#01" in prompt and row["number"] == 1
            assert el(".ed-reviews button").inner_text() == "#01"
            assert '"revision":3' in prompt and "request_version=1" in prompt
            assert all(abs(row["region"][k] - v) < 5 for k, v in
                       dict(x=250, y=300, width=500, height=500).items()), row
            assert state()["undo"] == 1
            el("#er-reply").fill("先看一下前后帧")
            assert el(".er-samples button").count() == 3
            for frame in (30, 50, 10):
                el(f'.er-samples button[data-frame="{frame}"]').click()
                el(".er-frame img").wait_for(state="visible", timeout=60000)
                assert el(".er-samples [aria-pressed=true]").get_attribute("data-frame") == str(frame)
                assert f"+{frame} 帧" in el(".er-context").inner_text()
                assert el(".er-rect").is_visible() == (frame == 10)
                assert el("#er-reply").input_value() == "先看一下前后帧"
            assert state()["revision"] == 3
            review("progress")
            wait(4)
            assert not notes()[0]["resolved"] and el(".er-reply").is_visible()
            assert notes()[0]["request_version"] == 2
            review("edit")
            el(".er-draw").click()
            el("#er-note").fill("请把标题移到左上角")
            review("save")
            wait(5)
            row = notes()[0]
            assert row["request_version"] == 3 and not row["reply"] and row["region"]["width"] == 0, row
            el("#er-reply").fill("已检查位置")
            review("resolve")
            wait(6)
            assert notes()[0]["resolved_revision"] == 5
            review("reopen")
            wait(7)
            assert notes()[0]["request_version"] == 5
            for width in (1440, 800, 390, 360):
                page.set_viewport_size(dict(width=width, height=850))
                for selector in ("#ed-reviews", ".er-detail", ".er-samples", ".er-samples button"):
                    assert el(selector).evaluate_all("els=>els.every(e=>e.scrollWidth<=e.clientWidth+1)"), (selector, width)
            screenshot("mobile")
            page.set_viewport_size(dict(width=1440, height=960))
            review("jump")
            assert el("#ed-range").input_value() == "10"
            click("range-clear")
            el(".ed-reviews button").click()
            review("close")
            seek(40)
            click("copy-keys")
            click("remove-key")
            wait(8)
            assert not state()["timeline"]["clips"][0].get("keys")
            seek(82)
            click("fit-keys")
            el("#ed-compare").wait_for()
            assert state()["revision"] == 8
            el("#ed-ab-range").fill("100")
            el("#ed-compare [data-side='0']").click()
            el("#ed-compare [data-side='1']").click()
            screenshot("fit")
            el(".ed-apply-keys").click()
            wait(9)
            assert state()["timeline"]["clips"][1]["keys"] == [dict(at=20, camera=camera)]
            click("fit-keys")
            page.wait_for_function("document.querySelector('#ed-message').textContent.includes('已有运镜')")
            assert state()["revision"] == 9 and not el("#ed-compare").count()
            click("undo")
            wait(10)
            click("redo")
            wait(11)
            seek(85)
            el('[data-copy-key="0"]').uncheck()
            el('[data-copy-key="39"]').uncheck()
            click("copy-keys")
            click("paste-keys")
            el(".ed-apply-keys").click()
            wait(12)
            assert [k["at"] for k in state()["timeline"]["clips"][1]["keys"]] == [5, 20]
            screenshot("keys")
            el("#ed-aspect").select_option("vertical")
            wait(13)
            assert notes()[0]["stale"] and not el(".ed-reviews button").count()
            click("reviews")
            el("#ed-reviews .er-warning").wait_for(state="visible")
            assert not el('#ed-reviews [data-er="jump"]').count()
            review("copy")
            assert "暂不试剪" in page.evaluate("window.copied")
            review("anchor")
            review("save")
            wait(14)
            assert not notes()[0]["stale"] and notes()[0]["start"] == 85
            review("delete")
            wait(15)
            assert not notes()
            review("close")
            # Presets use the same dry-run and A/B controls as clipboard paste.
            client.post(url, json=dict(revision=15, ops=[dict(op="set", clip=1, clear_motion=True)])).raise_for_status()
            click("refresh")
            wait(16)
            seek(5)
            el("#ed-key-form").evaluate("e=>e.open=true")
            el(".ed-paths [data-ed=path]").last.click()
            el("#ed-compare").wait_for()
            assert state()["revision"] == 16 and not state()["timeline"]["clips"][0].get("motion")
            el(".ed-apply-keys").click()
            wait(17)
            path = state()["timeline"]["clips"][0]
            assert path["keys"][7]["camera"]["zoom"] == 130
            assert path["zoom"] == path["motion"]["zoom"] == 100
            # Trim the head, then repeat the surviving material. Neither the
            # first matching time nor the old time can be assumed correct.
            note = dict(start=10, end=51, text="核对这句出现的位置",
                        region=dict(x=225, y=330, width=320, height=150))
            added = client.post(url + "/reviews", json=dict(revision=17, review=dict(action="add", note=note)))
            added.raise_for_status()
            ops = [dict(op="trim", clip=1, left=5, right=0), dict(op="duplicate", clip=1)]
            client.post(url, json=dict(revision=18, ops=ops)).raise_for_status()
            click("refresh")
            wait(19)
            before = state()
            click("reviews")
            assert notes()[0]["source_matches"] == [dict(start=5, end=46), dict(start=80, end=121)]
            assert el("#er-match").input_value() == ""
            review("match")
            assert "请先选择" in el("#ed-reviews [role=status]").inner_text()
            page.set_viewport_size(dict(width=360, height=850))
            el("#er-match").select_option("0")
            assert el(".er-detail").evaluate("e=>e.scrollWidth<=e.clientWidth+1")
            screenshot("candidates")
            review("match")
            el(".er-frame img").wait_for(state="visible", timeout=60000)
            assert el(".er-rect").is_visible()
            assert el(".er-time").inner_text() == "00:00:05 – 00:01:15"
            review("back")
            assert state() == before and notes()[0]["stale"]
            page.set_viewport_size(dict(width=1440, height=960))
            el("#er-match").select_option("1")
            review("match")
            el(".er-frame img").wait_for(state="visible", timeout=60000)
            assert "第 2 段 +5 帧" in el(".er-context").inner_text()
            assert el("#er-note").input_value() == note["text"]
            screenshot("relocate")
            el('.er-samples [data-frame="120"]').click()
            el(".er-frame img").wait_for(state="visible", timeout=60000)
            assert not el(".er-draw").count() and not el(".er-rect").is_visible()
            assert "第 2 段 +45 帧" in el(".er-context").inner_text()
            el(".er-frame").click()
            el('.er-samples [data-frame="80"]').click()
            assert el(".er-draw .er-rect").is_visible()
            review("save")
            wait(20)
            moved = notes()[0]
            assert moved["id"] == added.json()["item"]["id"] and moved["request_version"] == 2
            assert moved["number"] == 2
            assert not moved["stale"] and moved["region"] == note["region"]
            assert moved["sample_frames"] == [80, 100, 120] and "source_matches" not in moved
            assert state()["undo"] == before["undo"] and state()["timeline"] == before["timeline"]
            el('.er-samples [data-frame="100"]').click()
            el(".er-frame img").wait_for(state="visible", timeout=60000)
            screenshot("context")
            review("jump")
            assert el("#ed-range").input_value() == "100"
            assert state()["revision"] == 20
            # Group coincident notes even at maximum zoom. Nearby anchors can
            # split back out. A final-frame note must remain reachable.
            total = state()["frames"]
            for rev, start in enumerate((80, 81, 0, total - 1), 20):
                extra = dict(start=start, end=start + 1, text=f"同帧核对 {rev}")
                client.post(url + "/reviews", json=dict(
                    revision=rev, review=dict(action="add", note=extra))).raise_for_status()
            click("refresh")
            wait(24)
            pins = el(".ed-reviews button")
            assert pins.all_inner_texts() == ["#05", "3 条", "#06"]
            for width in (360, 800, 1440):
                page.set_viewport_size(dict(width=width, height=880))
                page.wait_for_function("""()=>{
                    const lane=document.querySelector('.ed-reviews');
                    return Number(lane.dataset.width)===lane.clientWidth;
                }""")
                assert pins.evaluate_all("""buttons=>buttons.every((b,i)=>{
                    const a=b.getBoundingClientRect(),parent=b.parentNode.getBoundingClientRect();
                    return a.left>=parent.left-1&&a.right<=parent.right+1&&
                      (!i||buttons[i-1].getBoundingClientRect().right<=a.left);
                })"""), width
            for _ in range(4):
                click("in")
            assert pins.all_inner_texts() == ["#05", "2 条", "#04", "#06"]
            click("fit")
            pins.nth(1).click()
            labels = el(".er-list strong")
            labels.first.wait_for(state="attached")
            assert labels.all_inner_texts() == ["#02", "#03", "#04"]
            assert el("#ed-reviews aside select").input_value() == "group"
            el(".er-list button").nth(1).click()
            assert el(".er-note").inner_text() == "同帧核对 20"
            review("copy")
            prompt = page.evaluate("window.copied")
            assert "#03" in prompt and "同帧核对" not in prompt and '"revision":24' in prompt
            assert next(r["id"] for r in notes() if r["number"] == 3) in prompt
            screenshot("cluster")
            search = el("#ed-reviews [type=search]")
            search.fill("#01")
            assert not labels.count() and not el("[data-er=copy]").count()
            search.fill("＃4")
            assert labels.all_inner_texts() == ["#04"]
            assert "#04" in el(".er-detail h3").inner_text()
            search.fill("")
            el("#er-reply").fill("还没提交的记录")
            search.fill("#02")
            assert el("#er-reply").input_value() == "还没提交的记录"
            assert "#04" in el(".er-detail h3").inner_text()
            review("close")
            pins.last.click()
            assert "#06" in el(".er-detail h3").inner_text()
            review("jump")
            assert el("#ed-range").input_value() == str(total - 1) and state()["revision"] == 24
            assert not errors, errors
            print("Numbered review groups, filter, relocation, context, layout, camera clipboard, A/B and undo passed")
        except Exception:
            screenshot("failure")
            print(errors, el("#ed-message").all_text_contents(), el("#ed-reviews footer").all_text_contents())
            raise
        finally:
            browser.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        fixtures(root)
        run(root, Path(sys.argv[1]).resolve())

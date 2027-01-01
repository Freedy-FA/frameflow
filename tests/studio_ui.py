"""End-to-end browser test. All media and model requests are local fixtures."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.server import ThreadingHTTPServer

import requests
from playwright.sync_api import sync_playwright

import studio_smoke as fixture


def check_ui(browser, url, refs, tmp, output):
    page = browser.new_page(viewport={"width": 1440, "height": 990}, accept_downloads=True)
    errors, resolved, groups = [], [], []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_default_timeout(30000)

    def intercept(route):
        if not route.request.url.startswith(url + "/"):
            errors.append("unexpected network request " + route.request.url[:80])
            route.abort()
        elif route.request.url.endswith("/api/studio/style"):
            groups.append(len(route.request.post_data_json["references"]))
            if groups == [2, 6, 1]:
                route.fulfill(status=503, json=dict(error="模拟第二组失败"))
            else:
                route.continue_()
        elif route.request.url.endswith("/api/resolve"):
            link = route.request.post_data_json["link"]
            resolved.append(link)
            if "bad" in link:
                route.fulfill(status=400, json=dict(error="模拟获取失败"))
            else:
                route.fulfill(json=refs[0 if "first" in link else 1])
        else:
            route.continue_()

    page.route("**/*", intercept)
    at = page.locator

    def capture(name, selector="#studio"):
        target = at(selector)
        target.wait_for()
        for width in (1440, 390):
            page.set_viewport_size({"width": width, "height": 990})
            overflow = target.evaluate("""node => Array.from(node.querySelectorAll('*')).filter(
                el => el.clientWidth && el.scrollWidth > el.clientWidth + 3 &&
                getComputedStyle(el).overflowX === 'visible' &&
                el.getBoundingClientRect().right > document.documentElement.clientWidth
            ).map(el=>[el.tagName,el.className,el.scrollWidth,el.clientWidth])""")
            assert not overflow, (name, width, overflow)
            assert target.evaluate("el=>el.getBoundingClientRect().right <= innerWidth+1"), name
            if output:
                target.screenshot(path=str(output / f"{name}-{width}.png"))
        page.set_viewport_size({"width": 1440, "height": 990})

    def click(action):
        at(f"#st-body [data-st='{action}']").first.click()

    def ready():
        page.wait_for_function("!document.querySelector('#st-body').inert")
        assert not errors, errors

    try:
        page.goto(url)
        at(".sk-pick").first.wait_for()
        initial_count = at("#skill-count").text_content()
        links = page.evaluate("""() => referenceLinks('https://www.douyin.com/?modal_id=1234567890123456789，'
            + 'https://www.douyin.com/video/1234567890123456789 '
            + 'https://www.iesdouyin.com/share/video/1234567890123456789/')""")
        assert len(links) == 1
        capture("start")
        click("analyze")
        ready()
        assert "授权" in at("#st-status").inner_text()
        assert not fixture.prompts
        at("[data-bind=rights]").check()
        at("[data-bind=links]").fill(
            "复制这条分享文案\nhttps://v.douyin.com/first/  https://v.douyin.com/second/，"
            "[链接](https://v.douyin.com/first/?foo=2)\nhttps://v.douyin.com/bad/")
        click("import")
        ready()
        assert len(resolved) == 3 and at(".st-ref").count() == 2, resolved
        assert "模拟获取失败" in at("#st-status").inner_text()
        assert at("[data-bind=links]").input_value() == "https://v.douyin.com/bad/"
        at("[data-bind=links]").fill("")
        click("local")
        ready()
        assert at(".st-ref .sk-audio").count() == 2
        assert not fixture.calls
        at("[data-bind=transcribe]").check()
        at("[data-bind=listen]").check()
        click("analyze")
        ready()
        at(".sk-review").wait_for()
        assert at(".sk-tabs button").count() == 2
        assert len(fixture.heard) == 2 and "BGM 听辨" in at("#sk-recap").inner_text()
        at(".sk-tabs button").nth(1).click()
        assert refs[1]["id"] in at("#sk-preview").get_attribute("src")
        at("[data-st=seek]").last.click()
        page.wait_for_function("document.getElementById('sk-preview').currentTime > 2")
        at("#sk-preview").evaluate("v=>v.pause()")
        capture("study")
        before = len(fixture.calls)
        click("save-study")
        ready()
        assert "已保存" in at(".sk-study [data-st=studies]").inner_text()
        page.evaluate("localStorage.clear()")
        page.reload()
        click("studies")
        at(".sk-records article").wait_for()
        at("#st-studies input").fill("色彩测试")
        capture("history", "#st-studies")
        at("[data-study=open]").click()
        at(".sk-review").wait_for()
        assert at(".sk-tabs button").count() == 2 and "口播转写" in at(".sk-review").inner_text()
        assert len(fixture.calls) == before
        click("save-skill")
        at("#st-rule-editor input[name=name]").fill("我的黑白观察")
        at("#st-rule-editor [name=look]").select_option("mono")
        at("#st-rule-editor [name=level]").select_option("timing")
        capture("edit", "#st-rule-editor")
        at("#st-rule-editor [type=submit]").click()
        at("#st-rule-editor").wait_for(state="hidden")
        assert "我的黑白观察" in at(".sk-sheet").inner_text()
        with page.expect_download() as event:
            click("export-skill")
        assert event.value.suggested_filename == "SKILL.md"
        md = event.value.path().read_text(encoding="utf8")
        assert "黑白" in md and "样片复述" not in md and "模拟转录" not in md
        if output:
            folder = output / md.splitlines()[1].split()[1]
            folder.mkdir(exist_ok=True)
            (folder/"SKILL.md").write_text(md, encoding="utf8")
        page.evaluate("localStorage.clear()")
        page.reload()
        at(".sk-pick").first.wait_for()
        assert "我的黑白观察" in at(".sk-pick").first.inner_text()
        click("library")
        capture("library", "#st-skills")
        at("#st-filter").fill("黑白观察")
        assert at(".sk-card").count() == 1
        at("[data-sk=edit]").click()
        at("#st-rule-editor [name=structure]").fill("用留白回应开头")
        at("#st-rule-editor [type=submit]").click()
        at("#st-rule-editor").wait_for(state="hidden")
        at("[data-sk=use]").first.click()
        assert at("[name=st-level][value=timing]").is_checked()
        assert at("#sk-recap").count() == 0
        assert "用留白回应开头" in at(".sk-sheet").inner_text()
        at("[data-bind=topic]").fill("海边的清晨")
        capture("direction")
        click("plan")
        ready()
        assert fixture.prompts[-1]["创作方向"]["视频 Skill"]["structure"] == "用留白回应开头"
        assert at("[data-scene=seconds]").input_value() == "3"
        assert at("[data-scene=seconds]").get_attribute("readonly") is not None
        at("[data-bind=source]").select_option("image")
        at("[data-bind=uploadRights]").check()
        click("fill")
        ready()
        capture("scene")
        at("#st-final-rights").check()
        click("produce")
        ready()
        at(".st-finish video").wait_for(timeout=40000)
        assert all(path.startswith("/v1/") for path in fixture.calls)
        assert "仅保存在本机" in at(".st-finish").inner_text()
        capture("finish")
        click("new")
        click("library")
        at(".sk-card").filter(has_text="生活纪实").locator("[data-sk=use]").click()
        assert at("[data-bind=aspect]").input_value() == "landscape"
        assert "柔和" in at(".sk-sheet").inner_text()
        click("library")
        page.once("dialog", lambda dialog: dialog.accept())
        at("[data-sk=delete]").first.click()
        page.wait_for_function("n=>document.querySelector('#skill-count').textContent === n", arg=initial_count)
        page.evaluate("localStorage.clear()")
        page.reload()
        at(".sk-pick").first.wait_for()
        for ref in refs:
            at("#st-local-ref").select_option(ref["id"])
        at("[data-bind=rights]").check()
        click("analyze")
        ready()
        assert "模拟第二组失败" in at("#st-status").inner_text()
        assert "已暂存 1 组" in at("#st-batch").inner_text()
        page.reload()
        at("#st-batch").wait_for()
        assert not at("[data-bind=rights]").is_checked()
        at("[data-bind=rights]").check()
        click("analyze")
        ready()
        assert groups == [2, 6, 1, 1], groups
        assert at(".sk-tabs button").count() == 7 and len(fixture.heard) == 2
        at("[data-studies]").click()
        page.once("dialog", lambda dialog: dialog.accept())
        at("[data-study=delete]").click()
        at(".sk-records .st-blank").wait_for()
        at("#st-studies [data-dismiss]").click()
        assert at(".sk-tabs button").count() == 7
        assert not errors, errors
        print("PASS: batch retry, local-only analysis, two recaps, seek, archive, restore, edit, export, reload, independent render, switch, delete, 390/1440 layout, recovery from failed group")
    except Exception:
        print("Status:", at("#st-status").text_content(), errors)
        if output:
            page.screenshot(path=str(output / "failed.png"))
        raise
    finally:
        page.close()


def main(exe, output=None):
    if output:
        output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as tmp:
        video = Path(tmp) / "sample.mp4"
        fixture.ffmpeg("-f", "lavfi", "-i", "color=c=green:s=256x256:r=30:d=3", "-f", "lavfi",
                       "-i", "sine=frequency=550:duration=3", "-c:v", "libx264", "-c:a", "aac", str(video))
        fixture.png = fixture.ffmpeg("-f", "lavfi", "-i", "color=skyblue:s=160x160", "-frames:v", "1",
                                     "-c:v", "png", "-f", "image2pipe", "-")
        mock = ThreadingHTTPServer(("127.0.0.1", 0), fixture.Stub)
        threading.Thread(target=mock.serve_forever, daemon=True).start()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        url = "http://127.0.0.1:" + str(port)
        client = requests.Session()
        client.trust_env = False
        app = subprocess.Popen([str(exe)], cwd=tmp, env=dict(os.environ, FRAMEFLOW_PORT=str(port),
                               FRAMEFLOW_DATA=tmp), stdout=subprocess.DEVNULL)
        try:
            for _ in range(80):
                try:
                    if client.get(url + "/api/health", timeout=1).ok:
                        break
                except requests.ConnectionError:
                    time.sleep(.1)
            response = client.post(url+"/api/studio/settings", headers={"X-Frameflow": "studio"},
                                   json=dict(base_url=f"http://127.0.0.1:{mock.server_port}/v1",
                                             vision="test", text="test", api_key="model-test",
                                             reasoning_effort="xhigh", image="image", asr="asr", listening="listening"))
            response.raise_for_status()
            refs = [client.post(url+"/api/import", files={"file": (f"色彩测试 {i}.mp4", video.read_bytes())},
                                data={"rights_confirmed": "true"}).json() for i in range(7)]
            with sync_playwright() as p:
                browser = p.chromium.launch(headless=True, channel=os.getenv("FRAMEFLOW_BROWSER"))
                try:
                    check_ui(browser, url, refs, tmp, output)
                finally:
                    browser.close()
        finally:
            app.terminate()
            app.wait(timeout=10)
            mock.shutdown()
            mock.server_close()


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve() if len(sys.argv)>2 else None)

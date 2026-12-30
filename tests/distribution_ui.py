"""Offline checks of the native account registry, consent, recovery and send UI.
A non-executable file is used as the server's browser so no site can be reached.
"""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import uuid

from playwright.sync_api import sync_playwright
import requests


def check(exe, root, output):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    studio = base + "/api/studio/"
    client = requests.Session()
    client.trust_env = False
    client.headers.update({"X-Frameflow": "studio"})
    disabled = root / "fixture.txt"
    disabled.write_text("no executable")
    env = dict(os.environ, FRAMEFLOW_PORT=str(port), VIDEO_WORKBENCH_DATA=str(root),
               FRAMEFLOW_PUBLISH_BROWSER=str(disabled))
    def start():
        proc = subprocess.Popen([str(exe)], cwd=root, env=env, stdout=subprocess.DEVNULL)
        for _ in range(100):
            try:
                if client.get(base + "/api/health", timeout=1).ok:
                    return proc
            except requests.ConnectionError:
                time.sleep(.09)
        proc.terminate()
        raise RuntimeError("startup")

    server = start()
    try:
        first = client.post(studio+"accounts", json={"label":"摄影日记","platform":"douyin"}).json()
        video = root/"sample.mp4"
        subprocess.run(["ffmpeg","-v","error","-f","lavfi","-i","color=c=green:s=200x200:d=1",
                        "-c:v","libx264",str(video)],check=True)
        task = client.post(base+"/api/import",files={"file":("sample.mp4", video.read_bytes())},
            data={"title":"海边的清晨","rights_confirmed":"true"}).json()
        server.terminate()
        server.wait(timeout=10)
        history=root/"tasks.json"
        data=json.loads(history.read_text(encoding="utf8"))
        data[0].update(stage="distributing",deliveries=[dict(label=first["label"],account_id=first["id"],
            platform="douyin",mode="publish",status="sending",job_id=str(uuid.uuid4()),message="正在提交")])
        history.write_text(json.dumps(data),encoding="utf8")
        server=start()
        assert client.get(base + "/api/tasks").json()[0]["deliveries"][0]["status"] == "unknown"
        assert not (root/"publish-profiles").exists()
        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True,channel=os.getenv("FRAMEFLOW_BROWSER"))
            page = browser.new_page(viewport=dict(width=1440,height=950))
            page.set_default_timeout(7500)
            errors=[]
            page.on("pageerror",lambda err:errors.append(str(err)))
            def intercept(route):
                if not route.request.url.startswith(base+"/"):
                    errors.append(route.request.url[:75])
                    route.abort()
                else:
                    route.continue_()
            page.route("**/*",intercept)
            at=page.locator
            def capture(key,selector):
                for width in [1440,390]:
                    page.set_viewport_size({"width":width,"height":950})
                    assert at(selector).evaluate("e=>e.scrollWidth<=e.clientWidth+1 && e.getBoundingClientRect().right<=innerWidth+1"), (key,width)
                    assert not at(selector).evaluate("""e=>[...e.querySelectorAll('*')].filter(
                      c=>c.clientWidth&&c.getBoundingClientRect().right>innerWidth+2).map(c=>c.className)"""),(key,width)
                    if output:
                        at(selector).screenshot(path=str(output / f"{key}-{width}.png"))
                page.set_viewport_size(dict(width=1440,height=950))
            page.goto(base+"/#distribution")
            hub=at("#pub-hub")
            form=hub.locator("form")
            form.wait_for()
            assert form.locator("select option").count()==8
            assert at("[name=matrix_key],[name=matrix_url]").count()==0
            for platform,label in [("douyin","剪辑小号"),("bilibili","慢镜工作室")]:
                form.locator("select").select_option(platform)
                form.locator("input").fill(label)
                form.locator("[type=submit]").click()
                hub.get_by_text(label,exact=True).wait_for()
            capture("accounts","#pub-hub")
            third=at("#pub-hub [data-account]").last
            third.locator("[data-pub=toggle]").click()
            third.get_by_text("已停用",exact=False).wait_for()
            third.locator("[data-pub=edit]").click()
            form.locator("input").fill("慢镜副号")
            form.locator("[type=submit]").click()
            hub.get_by_text("慢镜副号",exact=True).wait_for()
            hub.locator("[data-tab=history]").click()
            hub.locator("[data-pub=verify]").wait_for()
            capture("history","#pub-hub")
            hub.locator("[data-pub=verify]").click()
            at("#pub-resolve select").select_option("not_sent")
            at("#pub-resolve [name=verified]").check()
            at("#pub-resolve [type=submit]").click()
            hub.locator('[data-state="not_sent"]').wait_for()
            hub.locator("[data-close]").click()
            page.reload()
            at("[data-action=dispatch]").first.click()
            sender=at("#st-send")
            targets=sender.locator("[data-target]")
            targets.first.wait_for()
            assert targets.count()==2
            assert sender.locator("[data-mode]").input_value()=="assist"
            targets.first.check()
            sender.locator("[data-approve]").check()
            sender.locator("[data-mode]").select_option("publish")
            page.wait_for_function("!document.querySelector('#st-send [data-approve]').checked")
            for target in targets.all():
                target.check()
            sender.locator("[data-confirm]").click()
            assert "授权" in sender.locator("[role=status]").inner_text()
            sender.locator("[data-approve]").check()
            special=sender.locator("[data-copy]").first
            special.locator("[data-custom]").check()
            assert not sender.locator("[data-approve]").is_checked()
            assert special.locator("[data-headline]").input_value()=="海边的清晨"
            special.locator("[data-headline]").fill("很长的标题"*8)
            sender.locator("[data-approve]").check()
            sender.locator("[data-confirm]").click()
            assert "30" in sender.locator("[role=status]").inner_text()
            special.locator("[data-headline]").fill("摄影日记的标题")
            assert not sender.locator("[data-approve]").is_checked()
            special.locator("[data-description]").fill("日出与海浪")
            special.locator("[data-tags]").fill("清晨，#日出, 清晨")
            sender.locator("[data-approve]").check()
            capture("send","#st-send")
            with page.expect_request("**/dispatch") as outgoing:
                sender.locator("[data-confirm]").click()
            payload=outgoing.value.post_data_json
            assert payload["mode"]=="publish" and len(payload["targets"])==2
            assert all(t["platform"]=="douyin" for t in payload["targets"])
            assert len({t["account_id"] for t in payload["targets"]})==2
            assert payload["targets"][0]["title"]=="摄影日记的标题"
            assert payload["targets"][0]["tags"]==["清晨","日出"]
            assert "title" not in payload["targets"][1]
            sender.wait_for(state="hidden")
            for _ in range(60):
                result=client.get(base+"/api/tasks/"+task["id"]).json()
                if result["stage"]!="distributing":
                    break
                time.sleep(.1)
            assert [d["status"] for d in result["deliveries"]]==["not_sent","failed","failed"],result
            assert all("浏览器" in d["message"] for d in result["deliveries"][1:])
            assert [d["title"] for d in result["deliveries"][1:]]==["摄影日记的标题","海边的清晨"]
            assert result["title"]=="海边的清晨"
            at("#studio [data-publisher]").click()
            hub.locator("[data-tab=history]").click()
            hub.locator("input[type=search]").fill("摄影日记的标题")
            assert hub.locator("[data-entry]").count()==1
            hub.locator(".pub-snapshot summary").click()
            assert "日出与海浪" in hub.locator(".pub-snapshot").inner_text()
            capture("copy","#pub-hub")
            hub.locator("[data-close]").click()
            page.goto(base+"/#deliveries")
            hub.locator("[data-entries] [data-entry]").first.wait_for()
            assert hub.locator("[data-entry]").count()==3
            assert not errors,errors
            browser.close()
            print("PASS: isolated settings, 8 platforms, add, rename, disable, interrupted send, manual check, 2 accounts, consent reset, mobile/desktop, no external site")
    finally:
        if server.poll() is None:
            server.terminate()
            server.wait(timeout=10)


if __name__=="__main__":
    output=Path(sys.argv[2]).resolve() if len(sys.argv)>2 else None
    if output:
        output.mkdir(exist_ok=True,parents=True)
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(),Path(tmp),output)

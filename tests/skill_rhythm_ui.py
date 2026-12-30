"""Offline integration test for measured rules, dual previews and Skill changes."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright

from editor_smoke import check, ff, server


def sample(path, durations):
    args = []
    for color, duration in zip(("red", "lime", "blue"), durations):
        args.extend(["-f", "lavfi", "-i", f"color={color}:s=320x180:r=30:d={duration}"])
    ff(*args, "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0",
       "-pix_fmt", "yuv420p", "-c:v", "libx264", path)


def inspect(path, frames, size, mono):
    check(path, frames, size, False)
    data = ff("-i", path, "-vf", "crop=8:8", "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
    assert len(data) == frames * 8 * 8 * 3
    diffs = [max(rgb)-min(rgb) for rgb in zip(data[::3], data[1::3], data[2::3])]
    assert (max(diffs) <= 2) == mono
    # Green and blue both have a near-zero red channel.
    samples = [data[f*192:f*192+3] for f in [5, 26, 55]]
    if mono:
        assert samples[1][0] > samples[0][0] > samples[2][0], samples
    else:
        assert all(rgb[i] > 230 for i, rgb in enumerate(samples)), samples


def exercise(browser, client, root, url, output):
    page = browser.new_page(viewport={"width": 1420, "height": 960})
    page.set_default_timeout(20000)
    at = page.locator
    errors, previews = [], []
    page.on("pageerror", lambda e: errors.append(str(e)))

    def intercept(route):
        path = route.request.url
        if not path.startswith(url + "/") or any(path.endswith("/api/studio/" + action)
                for action in ["style", "plan", "generate", "test", "accounts", "style/combine"]):
            errors.append(path)
            route.abort()
        else:
            route.continue_()

    def record(response):
        if response.url.endswith("/skills/preview") and response.ok:
            previews.append(response)

    page.route("**/*", intercept)
    page.on("response", record)
    api = url + "/api/studio/skills"

    def click(action):
        at("#st-body [data-st=" + action + "]").first.click()
        page.wait_for_function("!document.querySelector('#st-body').inert")
        assert not errors, errors

    def capture(name, selector):
        for width in [390, 1440]:
            page.set_viewport_size({"width": width, "height": 960})
            box = at(selector)
            assert box.evaluate("el=>el.scrollWidth<=el.clientWidth+1"), (name, width)
            assert page.evaluate("document.documentElement.scrollWidth<=window.innerWidth+1")
            if output:
                page.screenshot(path=output / f"{name}-{width}.png")

    def values(key):
        return at("[data-scene=" + key + "]").evaluate_all("els=>els.map(e=>e.valueAsNumber)")

    def draft():
        return page.evaluate("JSON.parse(localStorage.getItem('frameflow.studio.v1'))")

    def choose(key):
        at("[data-pick]").select_option(key)
        page.wait_for_function("!document.querySelector('[data-explain]').innerText.includes('正在计算')")

    try:
        page.goto(url)
        at("[data-bind=rights]").check()
        at("[data-upload=refs]").set_input_files([root/"a.mp4", root/"b.mp4"])
        at(".st-ref").nth(1).wait_for()
        click("local")
        click("local-skill")
        rhythm = at("[data-rhythm]")
        assert "综合 2 条" in rhythm.locator("option:checked").inner_text()
        assert "未识别画面" in at("#st-rule-editor").inner_text()
        combined = at("#st-timing").input_value()
        assert combined.count("/") == 2, combined
        at("#st-rule-editor [name=name]").fill("留白与节奏")
        rhythm.select_option("1")
        first = at("#st-timing").input_value()
        rhythm.select_option("2")
        second = at("#st-timing").input_value()
        assert len({first, second, combined}) == 3, (first, second, combined)
        rhythm.select_option("0")
        assert at("#st-rule-editor [name=name]").input_value() == "留白与节奏"
        capture("rhythm", "#st-rule-editor")
        at("#st-timing").fill("0.5 / 1 / 1.5")
        at("#st-rule-editor [type=submit]").click()
        at(".sk-sheet").wait_for()
        saved = client.get(api).json()[0]
        assert saved["source_count"] == 2 and saved["timing"] == [.5, 1, 1.5]
        assert "a.mp4" not in str(saved) and "b.mp4" not in str(saved)
        other = client.post(api, json=dict(aspect="square", level="timing", timing=[.6, 1.8],
            rules=dict(saved["rules"], name="黑白短剪", look="mono"))).json()
        key = dict(id=other["id"], revision=1)
        assert client.post(api+"/rhythm", json=dict(skill=key, shots=3)).json() == [.4, .8, 1.2]
        for invalid in [dict(skill=key, shots=0), dict(skill=dict(key, revision=2), shots=1),
                        dict(references=[]), dict(skill=key, shots=1, references=[])]:
            assert client.post(api+"/rhythm", json=invalid).status_code >= 400
        click("quick")
        click("audition")
        at("[data-apply]:enabled").wait_for()
        assert at("[data-render]").is_disabled()
        at("#st-audition [data-dismiss]").first.click()
        at("[data-bind=uploadRights]").check()
        at("[data-upload=batch]").set_input_files(root/"source.mp4")
        at("[data-scene=start]").nth(2).wait_for()
        assert values("start") == [0, .5, 1.5]
        at("[data-scene=line]").first.fill("开场")
        at("[data-bind=title]").fill("彩色与黑白")
        at("[data-bind=subtitles]").uncheck()
        before = draft()
        click("audition")
        too_long = next(i for i in client.get(api).json() if i["rules"]["name"] == "生活纪实")
        choose(too_long["id"])
        assert at("[data-apply]").is_disabled()
        assert "素材不够长" in at("#st-audition [role=alert]").text_content()
        at("[data-scope]").select_option("look")
        assert at("[data-apply]").is_enabled()
        at("[data-apply]").click()
        assert values("seconds") == [.5, 1, 1.5]
        click("undo-skill")
        assert draft()["plan"] == before["plan"]
        click("audition")
        choose(other["id"])
        at("[data-frame]").select_option("skill")
        at("[data-render]:enabled").click()
        at("[data-play]").wait_for(timeout=40000)
        assert len(previews) == 2, errors
        assert len(client.get(url+"/api/tasks").json()) == 2
        for response in previews:
            mono = response.request.post_data_json["look"] == "mono"
            movie = root / ("B.mp4" if mono else "A.mp4")
            movie.write_bytes(response.body())
            inspect(movie, 72 if mono else 90, (360, 360) if mono else (640, 360), mono)
        at("[data-play]").click()
        page.wait_for_function("Array.from(document.querySelectorAll('#st-audition video')).every(v=>v.currentTime>.2)")
        at("#st-audition video").evaluate_all("els=>els.forEach(v=>v.pause())")
        capture("audition", "#st-audition")
        at("[data-apply]").click()
        assert values("start") == [0, .4, 1.2]
        assert values("seconds") == [.4, .8, 1.2]
        page.reload()
        at("[data-st=undo-skill]").wait_for()
        click("undo-skill")
        assert draft()["plan"] == before["plan"]
        assert draft()["aspect"] == "landscape" and draft()["skill"] == before["skill"]
        click("audition")
        choose(other["id"])
        at("[data-frame]").select_option("skill")
        at("[data-apply]:enabled").click()
        assert at("[data-scene=line]").first.input_value() == "开场"
        assert at("[data-bind=title]").input_value() == "彩色与黑白"
        at("#st-final-rights").check()
        click("produce")
        at(".st-finish video").wait_for(timeout=45000)
        task = next(t for t in client.get(url+"/api/tasks").json() if t.get("production"))
        prod = task["production"]
        assert prod["local_only"] and prod["level"] == "adapt" and prod["skill"] == key
        assert prod["references"] == [] and prod["report"]["rules"]["look"] == "mono"
        inspect(root/task["file_path"], 72, (1080, 1080), True)
        prod["plan"]["scenes"][0]["seconds"] = .8
        r = client.post(url+"/api/studio/produce", json=dict(production=prod, rights_confirmed=True,
                                                            targets=[], confirm_publish=False))
        assert r.status_code == 400 and "逐镜模式" in r.json()["error"], r.text
        assert not list((root/"剪辑 测试"/"renders").glob("audition-*"))
        assert not errors, errors
        print("PASS: combined rhythm, reviewed rules, fit, clip bounds, A/B MP4, look only, undo after reload, 72-frame square render")
    except Exception:
        print("Errors:", errors, at("#st-status").text_content(), at("#st-audition").inner_text()[:350])
        if output:
            page.screenshot(path=output/"rhythm-failure.png")
        raise
    finally:
        page.close()


def main(exe, output=None):
    if output:
        output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        sample(root/"a.mp4", [1, 1, 1])
        sample(root/"b.mp4", [.5, 1, 1.5])
        sample(root/"source.mp4", [.5, 1, 2])
        with server(exe, root) as (client, url):
            browser = pw.chromium.launch(headless=True, channel=os.getenv("FRAMEFLOW_BROWSER"))
            try:
                exercise(browser, client, root, url, output)
            finally:
                browser.close()


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None)

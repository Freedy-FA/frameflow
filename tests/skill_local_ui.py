"""Test a local-only Skill with no model configured and no external requests."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from playwright.sync_api import sync_playwright
from editor_smoke import server, ff


def exercise(browser, client, root, url, output):
    page = browser.new_page(viewport={"width": 1366, "height": 900})
    page.set_default_timeout(15000)
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))

    def intercept(route):
        path = route.request.url
        if not path.startswith(url + "/") or any(path.endswith("/api/studio/" + endpoint)
            for endpoint in ["style", "plan", "generate", "accounts", "test"]):
            errors.append(path)
            route.abort()
        else:
            route.continue_()

    page.route("**/*", intercept)
    page.goto(url)
    at = page.locator

    def click(name):
        at(f"#st-body [data-st={name}]").first.click()

    def ready():
        page.wait_for_function("!document.querySelector('#st-body').inert")
        assert not errors, errors

    def capture(name):
        for width in (1366, 390):
            page.set_viewport_size({"width": width, "height": 900})
            assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1")
            if output:
                page.screenshot(path=output / f"{name}-{width}.png")
        page.set_viewport_size({"width": 1366, "height": 900})

    try:
        assert not client.get(url + "/api/studio/settings").json()["vision"]
        at("[data-bind=rights]").check()
        at("[data-upload=refs]").set_input_files(root / "sample.mp4")
        at(".st-ref").wait_for()
        click("local")
        ready()
        click("local-skill")
        dialog = at("#st-rule-editor")
        assert dialog.locator("[name=aspect]").input_value() == "landscape"
        assert dialog.locator("#st-timing").input_value()
        for name, value in dict(name="光影对照", summary="展示细节", structure="转向全景",
                                visuals="几何构图", narration="保留空镜", music="无配乐").items():
            dialog.locator(f"[name={name}]").fill(value)
        dialog.locator("[name=look]").select_option("mono")
        dialog.locator("[name=level]").select_option("timing")
        at("#st-timing").fill("1 / 0.1 / 90")
        assert not at("#st-timing").evaluate("el=>el.checkValidity()")
        dialog.locator("[data-reset]").click()
        at("#st-timing").fill("0.5，1 / 1.5")
        assert "3 镜" in at("[data-meter]").inner_text()
        dialog.locator("[data-add-markers]").click()
        dialog.locator("[data-actions]").fill("1 / 15 / 超出首镜")
        dialog.locator("[type=submit]").click()
        dialog.locator("[role=status]:visible").wait_for()
        assert "第 1 镜" in dialog.locator("[role=status]").inner_text()
        dialog.locator("[data-actions]").fill("1 / 14 / 开场\n\n3 / 0 / 复验")
        dialog.locator("[type=submit]").click()
        at(".sk-sheet").wait_for()
        assert "光影对照" in at(".sk-sheet").inner_text()
        saved = [s for s in client.get(url + "/api/studio/skills").json() if s.get("updated_at")]
        assert [s["rules"]["name"] for s in saved] == ["光影对照"]
        click("quick")
        assert not at("[data-bind=voice]").is_checked()
        assert at("[data-bind=source]").input_value() == "local"
        assert at("[data-scene=seconds]").count() == 3
        at("[data-bind=uploadRights]").check()
        at("[data-upload=batch]").set_input_files(root / "sample.mp4")
        at("[data-scene=start]").nth(2).wait_for()
        ready()
        assert at("[data-scene=start]").evaluate_all("els=>els.map(el=>el.valueAsNumber)") == [0, .5, 1.5]
        assert at("[data-scene=seconds]").evaluate_all("els=>els.map(el=>el.valueAsNumber)") == [.5, 1, 1.5]
        capture("arrange")
        click("timeline")
        at("#ed-version").wait_for()
        pid = client.get(url + "/api/studio/timelines").json()[0]["id"]
        cut = client.get(url + "/api/studio/timelines/" + pid).json()
        assert [c.get("markers", []) for c in cut["timeline"]["clips"]] == [
            [dict(at=14, text="开场")], [], [dict(at=0, text="复验")]]
        at('[data-ed="close"]:visible').first.click()
        at("#st-final-rights").check()
        click("produce")
        ready()
        at(".st-finish video").wait_for(timeout=45000)
        task = next(t for t in client.get(url+"/api/tasks").json() if t.get("production"))
        assert task["stage"] == "ready" and not task.get("deliveries")
        assert task["production"]["local_only"]
        assert task["production"]["references"] == []
        assert [c["in_seconds"] for c in task["montage"]["clips"]] == [0, .5, 1.5]
        file = root / task["file_path"]
        info = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_streams",
                                                  "-of", "json", file]))["streams"]
        assert len(info) == 1 and info[0]["nb_frames"] == "90"
        assert info[0]["width"] > info[0]["height"]
        pixels = ff("-i", file, "-vf", "crop=8:8", "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
        assert len(pixels) == 90*8*8*3
        assert all(max(rgb)-min(rgb) <= 2 for rgb in zip(pixels[::3], pixels[1::3], pixels[2::3]))
        assert len(set(pixels[::8*8*3])) >= 3
        assert not errors, errors
        print("PASS: no model configured, local study, custom timing, sequential cuts, 90 grayscale frames")
    except Exception:
        print("Status:", at("#st-status").text_content(), errors)
        if output:
            page.screenshot(path=output/"local-failed.png")
        raise
    finally:
        page.close()


def main(exe, output=None):
    if output:
        output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        ff("-f", "lavfi", "-i", "color=red:s=320x180:r=30:d=0.5",
           "-f", "lavfi", "-i", "color=lime:s=320x180:r=30:d=1",
           "-f", "lavfi", "-i", "color=blue:s=320x180:r=30:d=1.5",
           "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0",
           "-pix_fmt", "yuv420p", "-c:v", "libx264", root / "sample.mp4")
        with server(exe, root) as (client, url):
            browser = pw.chromium.launch(headless=True, channel=os.getenv("FRAMEFLOW_BROWSER"))
            try:
                exercise(browser, client, root, url, output)
            finally:
                browser.close()


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None)

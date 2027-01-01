"""Verify frameflow's Markdown round trip and its one-click example offline."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright
from editor_smoke import server


def exercise(browser, client, binary, url, output):
    page = browser.new_page(viewport={"width": 1440, "height": 980}, accept_downloads=True)
    page.set_default_timeout(20000)
    at = page.locator
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))

    def local_only(route):
        path = route.request.url
        if not path.startswith(url + "/") or path.endswith(("/style", "/plan", "/generate", "/accounts", "/test")):
            errors.append(path)
            route.abort()
        else:
            route.continue_()

    page.route("**/*", local_only)
    api = url + "/api/studio/skills"
    builtins = client.get(api).json()
    coast = next(row for row in builtins if row.get("material_pack") == "coast")
    original = dict(coast["rules"], name="黑白海岸", look="mono",
                    rhythm="开头连续切换细节。\n结尾放慢，停留在夜色里。")
    request = dict(rules=original, timing=[1, 1.5, 1.5, 2, 2, 2.5, 3], level="timing", aspect="vertical")
    with tempfile.TemporaryDirectory() as other:
        with server(binary, Path(other)) as (foreign, second):
            remote_api = second + "/api/studio/skills"
            row = foreign.post(remote_api, json=request).json()
            data = foreign.get(f"{remote_api}/{row['id']}/markdown").content
            assert "黑白海岸" in data.decode("utf-8")
    if output:
        (output/"SKILL.md").write_bytes(data)

    def load_file(contents):
        at("#st-skill-file").set_input_files({"name": "SKILL.md", "mimeType": "text/markdown", "buffer": contents})

    def capture(name):
        for width in [390, 1440]:
            page.set_viewport_size({"width": width, "height": 980})
            assert page.evaluate("document.documentElement.scrollWidth<=innerWidth+1")
            assert page.evaluate("Array.from(document.querySelectorAll('dialog[open]')).every(el=>el.scrollWidth<=el.clientWidth+1)")
            if output:
                page.screenshot(path=output / f"{name}-{width}.png")
    try:
        page.goto(url)
        at("[data-st=example]").wait_for()
        assert client.get(url + "/api/materials").json()["items"] == []
        for preset in builtins:
            md = client.get(f"{api}/{preset['id']}/markdown").text
            copy = page.evaluate("text=>parseFrameflowSkill(text)", md)
            assert copy == {field: preset[field] for field in copy}
        at("#st-body [data-st=library]").click()
        at("#st-catalog .sk-card").first.wait_for()
        load_file(data + b"\n### extra\nhttps://example.invalid/ignored.png")
        at("#st-skills [role=status]:visible").wait_for()
        assert not at("#st-rule-editor").is_visible() and client.get(api).json() == builtins
        load_file(b"\xef\xbb\xbf" + data.replace(b"\n", b"\r\n"))
        at("#st-rule-editor").wait_for()
        capture("check-import")
        assert at("#st-rule-editor [name=rhythm]").input_value() == original["rhythm"]
        assert client.get(api).json() == builtins
        at("#st-rule-editor [type=submit]").click()
        at("#st-rule-editor").wait_for(state="hidden")
        saved = client.get(api).json()[0]
        assert saved["id"] != row["id"] and saved["source_count"] == 0
        assert request == {k: saved[k] for k in request}
        load_file(data)
        at("#st-rule-editor [type=submit]").click()
        at("#st-rule-editor").wait_for(state="hidden")
        entries = client.get(api).json()
        assert entries[2:] == builtins and entries[1] == saved and entries[0]["id"] != saved["id"]
        at("#st-skills [data-dismiss]").click()
        at("[data-st=example]").click()
        at("[data-render]:enabled").wait_for()
        assert at("[data-scene=material_id]").count() == 7
        assert len(client.get(url + "/api/materials").json()["items"]) == 7
        before = client.post(api+"/example", json={}).json()
        after = client.post(api+"/example", json={}).json()
        assert len(before) == 7 and before == after
        assert len(client.get(url + "/api/materials").json()["items"]) == 7
        assert [i["id"] for i in before] == at("[data-scene=material_id]").evaluate_all("els=>els.map(el=>el.value)")
        assert "黑白海岸" in at("[data-side=B]").inner_text()
        at("[data-play]").wait_for(timeout=60000)
        page.wait_for_function("Array.from(document.querySelectorAll('#st-audition video')).every(v=>v.readyState>=2)")
        at("#st-audition video").evaluate_all("els=>els.forEach(v=>v.currentTime=4.3)")
        page.wait_for_function("Array.from(document.querySelectorAll('#st-audition video')).every(v=>!v.seeking)")
        capture("coast")
        page.set_viewport_size({"width": 1280, "height": 720})
        assert at("#st-audition").evaluate("el=>el.scrollHeight<=el.clientHeight+1")
        at("[data-apply]").click()
        assert "13.5 秒" in at("#st-body h3").first.inner_text()
        at("button[data-library]:visible").first.click()
        at(".sk-card").filter(has_text="生活纪实").locator("[data-sk=try]").click()
        at("[data-apply]:enabled").wait_for()
        assert "生活纪实" in at("[data-side=B]").inner_text()
        at("#st-audition [data-dismiss]").first.click()
        assert "13.5 秒" in at("#st-body h3").first.inner_text()
        assert not client.get(url+"/api/tasks").json()
        assert not at("[data-bind=voice]").is_checked()
        assert not at("#st-final-rights").is_checked()
        assert not errors, errors
        print("PASS: two separate servers, Markdown review, multiline text, same-name copies, invalid format, sample reuse and two playable coastal cuts")
    except Exception:
        if output:
            page.screenshot(path=output/"exchange-failure.png")
        print("Errors:", errors, at("#st-status").text_content(), at("#st-skills [role=status]").text_content())
        raise
    finally:
        page.close()


def main(exe, output=None):
    if output:
        output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        with server(exe, root) as (client, url):
            browser = pw.chromium.launch(headless=True, channel=os.getenv("FRAMEFLOW_BROWSER"))
            try:
                exercise(browser, client, exe, url, output)
            finally:
                browser.close()


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    main(binary, Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None)

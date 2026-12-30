"""Offline browser regression for mapping, editing, hearing and reopening a speech cut."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright

from editor_groups import spoken_project
from editor_precision import prepare
from editor_smoke import fixtures, server


def exercise(root, exe):
    fixtures(root)
    with server(exe, root) as (client, base), sync_playwright() as pw:
        _, _, image, _ = prepare(root, client, base)
        url, original, script, _, _ = spoken_project(client, base, image)
        path = root / "原稿.srt"
        path.write_text(script, encoding="utf-8-sig")
        browser = pw.chromium.launch(channel=os.getenv(
            "FRAMEFLOW_BROWSER", "msedge" if os.name == "nt" else "chromium"))
        page = browser.new_page(viewport={"width": 1440, "height": 960}, locale="zh-CN")
        page.set_default_timeout(15000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        el = page.locator

        def idle():
            page.wait_for_function("""!!document.querySelector('#ed-version') &&
                !document.querySelector('#timeline-editor[aria-busy]')""")

        def click(name):
            el(f'[data-ed="{name}"]:visible').first.click()
            idle()

        def select(*nums):
            for n in nums:
                el(f'[data-sentence="{n}"]').check()

        def check_plan():
            assert el("[data-review]").count() == 17
            assert el('[data-review="2"]').is_disabled()
            assert el('[data-review="2"]').is_checked()
            assert "900 帧" in el(".ed-plan").inner_text()
            assert "29.367 秒" in el(".ed-plan").inner_text()

        try:
            page.goto(base + "/#timeline/" + original["id"])
            idle()
            click("transcript")
            el("#ed-grouping summary").click()
            el('[data-file="script"]').set_input_files(path)
            idle()
            assert "18 组" in el("#ed-grouping summary").inner_text()
            select(6, 7)
            click("group-bind")
            select(6)
            click("group-break")
            assert "18 组" in el("#ed-grouping summary").inner_text()
            select(6, 7)
            click("group-bind")
            select(4)
            click("group-require")
            assert "17 组" in el("#ed-grouping summary").inner_text()
            for width in (390, 1440):
                page.set_viewport_size({"width": width, "height": 960})
                for box in ("#timeline-editor", "#ed-fields"):
                    assert el(box).evaluate("e=>e.scrollWidth<=e.clientWidth+2")
            click("group-assistant")
            el("#ed-duration").fill("30")
            click("dialogue-prompt")
            click("suggest")
            check_plan()
            # An over-budget choice must revert immediately. check() would
            # demand the invalid checked state survive the request.
            assert not el('[data-review="4"]').is_checked()
            el('[data-review="4"]').click()
            idle()
            assert "至少增加 138 帧" in el("#ed-message").inner_text()
            assert "34.60 秒" in el("#ed-message").inner_text()
            assert not el('[data-review="4"]').is_checked()
            el('[data-ed="audition"]:visible').first.click()
            video = el("#ed-audition video")
            video.wait_for(timeout=90000)
            page.wait_for_function("document.querySelector('#ed-audition video').currentTime>6")
            assert video.evaluate("e=>e.currentTime") < 10
            el("#ed-audition button", has_text="完整播放").click()
            assert video.evaluate("e=>e.currentTime") < 2
            click("back-to-plan")
            el(".ed-save-trial summary").click()
            el("#ed-trial-name").fill("分行版")
            el("#ed-trial-form button").click()
            idle()
            page.reload()
            idle()
            click("assistant")
            click("trials")
            click("trial-resume")
            check_plan()
            assert "17 组" in el("#ed-unit-info").inner_text()
            assert "必留 1 行" in el("#ed-unit-info").inner_text()
            el("#ed-unit").select_option("lines")
            click("suggest")
            assert el("[data-review]").count() == 26
            assert el('[data-review="3"]').is_disabled()
            assert client.get(url).json() == original
            assert not errors, errors
            print("PASS: groups on phone and desktop, preview joins, pins and budget after reload")
        finally:
            browser.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        exercise(Path(folder), Path(sys.argv[1]).resolve())

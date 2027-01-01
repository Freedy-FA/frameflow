"""Exercise the default UI, explicit unlinked edit, lock and undo on an isolated build.

From repository root: python -X utf8 docs/research/2026-12-30/recheck.py <binary> <new.json>
Requires the dependencies of reproduce.py and Pillow. This uses no user project or external model.
"""
import contextlib
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from PIL import Image, ImageDraw
from playwright.sync_api import sync_playwright
from reproduce import check, color_at, ff, fixtures, main as initial_experiments, send, server, upload, workspace

SRT = ("1\n00:00:00,000 --> 00:00:00,800\n第一句\n\n"
       "2\n00:00:01,000 --> 00:00:02,000\n第二句\n\n"
       "3\n00:00:02,500 --> 00:00:03,000\n第三句\n")


def ui_cut(exe, browser, mode):
    with workspace() as tmp, server(exe, Path(tmp)) as (c, base):
        root = Path(tmp)
        fixtures(root)
        task = upload(c, base, "import", "source.mp4", (root / "source.mp4").read_bytes())
        pic = upload(c, base, "materials", "still.png", (root / "still.png").read_bytes())
        api = base + "/api/studio/timelines"
        project = send(c, api, json={"kind": "task", "id": task["id"]})
        url = api + "/" + project["id"]
        overlay = dict(start=75, frames=15, content=dict(
            kind="overlay", media={"material": pic["id"]}, width=25, x=100, y=0))
        title = dict(start=15, frames=75, content=dict(kind="text", text="例", x=12, y=18, size=48))
        before = send(c, url, json=dict(revision=1, ops=[
            dict(op="import_srt", srt=SRT), dict(op="layer", item=overlay), dict(op="layer", item=title)]))
        p = browser.new_page(viewport={"width": 1440, "height": 940}, locale="zh-CN")
        p.set_default_timeout(12000)
        p.route("**/*", lambda r: r.continue_() if r.request.url.startswith(base + "/") else r.abort())
        errors = []
        p.on("pageerror", lambda e: errors.append(str(e)))
        loc = p.locator

        def click(action):
            loc(f'#timeline-editor [data-ed="{action}"]').first.click()

        def version(n):
            p.wait_for_function("n=>document.querySelector('#ed-version')?.textContent.endsWith('v'+n)", arg=n)

        try:
            p.goto(base)
            loc(".st-heading [data-editor]").click()
            click("open")
            version(2)
            toggle = loc('[data-ed="ripple"]')
            default = toggle.get_attribute("aria-pressed") if toggle.count() else None
            if mode != "default" and default is None:
                return None
            if mode == "unlinked" and default == "true":
                click("ripple")
            if mode == "locked":
                loc("#ed-tracks [data-layer='0']").click()
                click("layer-pin")
                version(3)
                before = c.get(url, timeout=10).json()
                assert before["timeline"]["layers"][0]["locked"]
            enabled = toggle.get_attribute("aria-pressed") == "true" if default is not None else None
            click("transcript")
            loc('#ed-lines [data-ed="edit-line"][data-line="2"]').click()
            click("cut-line")
            loc(".ed-plan").wait_for()
            plan = loc(".ed-plan").inner_text()
            click("audition")
            loc("#ed-audition[open]").wait_for(timeout=60000)
            assert c.get(url, timeout=10).json()["revision"] == before["revision"]
            click("accept-plan")
            version(before["revision"] + 1)
            after = c.get(url, timeout=10).json()
            render = c.post(url + "/preview", json={"revision": after["revision"]}, timeout=90)
            render.raise_for_status()
            mp4 = root / "after.mp4"
            mp4.write_bytes(render.content)
            check(mp4, 90, (640, 360))
            gold = [color_at(mp4, t, 560, 44)[0] > 180 for t in (1.7, 2.7)]
            line = next(l["start"] for l in after["transcript"] if l["text"] == "第三句")
            pic, caption = after["timeline"]["layers"]
            click("undo")
            version(after["revision"] + 1)
            undone = c.get(url, timeout=10).json()
            restored = all(undone[k] == before[k] for k in ("timeline", "transcript", "frames"))
            assert restored and not errors and line == 45 and after["frames"] == 90
            assert gold == [pic["start"] == 45, pic["start"] == 75] and any(gold)
            return dict(toggle_default=default, linked=enabled, locked=pic.get("locked", False),
                        line3_frame=line, overlay_frame=pic["start"], delta_frames=pic["start"] - line,
                        spanning_title_start=caption["start"], spanning_title_frames=caption["frames"],
                        gold_visible_at_1_7s_and_2_7s=gold, undo_exact=restored,
                        preview_kept_revision=True, plan_mentions_linkage="附加片段" in plan)
        finally:
            p.close()


def arrows(exe):
    """A changed background is incidental. The actual criterion is arrow direction."""
    with workspace() as tmp, server(exe, Path(tmp)) as (c, base):
        root = Path(tmp)
        truth = {}
        for bg, color in enumerate(("#1f4f8b", "#c94e22")):
            for flip in (False, True):
                im = Image.new("RGB", (480, 270), color)
                ImageDraw.Draw(im).polygon([(122, 119), (280, 119), (280, 80), (360, 135),
                                           (280, 190), (280, 151), (122, 151)], fill="white")
                if flip:
                    im = im.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
                direction = "left" if flip else "right"
                if int(flip) == bg:
                    im.save(root / f"{bg}.png")
                else:
                    path = root / f"IMG_{bg}.png"
                    im.save(path)
                    item = upload(c, base, "materials", path.name, path.read_bytes())
                    truth[item["id"]] = direction
        ff("-framerate", "1", "-i", root / "%d.png", "-r", "30", "-c:v", "libx264",
           "-pix_fmt", "yuv420p", root / "reference.mp4")
        task = upload(c, base, "import", "reference.mp4", (root / "reference.mp4").read_bytes())
        url = base + "/api/tasks/" + task["id"]
        send(c, url + "/analyze", json={"scene_threshold": .15, "min_shot_seconds": .4})
        for _ in range(200):
            task = c.get(url, timeout=10).json()
            if task.get("analysis"):
                break
            time.sleep(.1)
        shots = task["analysis"]["shots"]
        assert len(shots) == 2
        rows = send(c, url + "/match-materials", json={
            "expected_updated_at": task["updated_at"],
            "choices": [dict(index=s["index"], material_id=None, keyword="") for s in shots]})
        targets = ["right", "left"]
        results = [truth.get(r["material_id"]) for r in rows]
        return {"target_direction": targets, "selected_direction": results, "filled": sum(map(bool, results)),
                "correct": sum(i == j for i, j in zip(targets, results))}


def run(exe, out):
    assert not out.exists(), "Choose a new output file"
    data = {"sha256": hashlib.sha256(exe.read_bytes()).hexdigest(), "web": {}}
    with tempfile.TemporaryDirectory() as tmp:
        # The workbench logs its startup URL to the inherited stdout.
        # Capture only Python's JSON output in the temporary file.
        path = Path(tmp) / "initial.json"
        with path.open("w", encoding="utf8") as f, contextlib.redirect_stdout(f):
            initial_experiments(exe)
        data["baseline"] = json.loads(path.read_text(encoding="utf8"))
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER") or (
            "msedge" if os.name == "nt" else None), headless=True)
        try:
            for mode in ("default", "unlinked", "locked"):
                data["web"][mode] = ui_cut(exe, browser, mode)
                print(mode, data["web"][mode])
                if mode == "default" and data["web"][mode]["toggle_default"] is None:
                    break
        finally:
            browser.close()
    data["arrow_test"] = arrows(exe)
    with out.open("x", encoding="utf8") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))

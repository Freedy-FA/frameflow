"""Reproduce three Frameflow product observations, locally and with synthetic fixtures.

Run in the repo root with the same prerequisites as tests/skill_rhythm_ui.py.
No production data, accounts, external models, or existing server required.
"""
import io
from contextlib import contextmanager
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "tests"))
from editor_smoke import check, color_at, ff, fixtures, server

COLORS = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0),
          (0, 255, 255), (255, 0, 255), (255, 255, 255)]
WORDS = "红色 绿色 蓝色 黄色 青色 品红 白色".split()


@contextmanager
def workspace():
    """A terminating media reader can briefly hold its Windows working directory."""
    directory = tempfile.TemporaryDirectory(prefix="ff-study-")
    try:
        yield directory.name
    finally:
        for attempt in range(20):
            try:
                directory.cleanup()
                break
            except PermissionError:
                if os.name != "nt" or attempt == 19:
                    raise
                time.sleep(.15)


def send(c, url, **kw):
    r = c.post(url, timeout=90, **kw)
    if not r.ok:
        raise RuntimeError((r.status_code, r.text[:300]))
    return r.json()


def upload(c, base, kind, name, data):
    return send(c, base + "/api/" + kind, files={"file": (name, io.BytesIO(data))},
                data={"rights_confirmed": "true", **({"title": "研究样片"} if kind == "import" else {})})


def library_run(exe, browser, naming, pictures, video):
    with workspace() as tmp, server(exe, Path(tmp)) as (c, base):
        names = {"camera": [f"IMG_{i:04d}" for i in range(7)],
                 "descriptive": WORDS, "misleading": WORDS[1:] + WORDS[:1]}[naming]
        truth = {}
        for i, name in enumerate(names):
            item = upload(c, base, "materials", name + ".png", pictures[i])
            truth[item["id"]] = WORDS[i]

        # Creative studio. Open an empty seven-shot project, no batch placement.
        page = browser.new_page(viewport={"width": 1440, "height": 960})
        page.set_default_timeout(16000)
        page.route("**/*", lambda route: route.continue_() if route.request.url.startswith(
            base + "/") else route.abort())
        page.goto(base)
        loc = page.locator
        loc('[data-st="use"]').filter(has_text="节拍快剪").first.click()
        loc('[data-st="quick"]').first.click()
        loc("[data-bind=uploadRights]").check()
        assert loc("[data-bind=source]").input_value() == "local"
        for i, word in enumerate(WORDS):
            loc("[data-scene=keyword]").nth(i).fill(word)
        loc("[data-st=fill]").click()
        page.wait_for_function("!document.querySelector('#st-body').inert")
        selected = loc("[data-scene=material_id]").evaluate_all("els=>els.map(e=>e.value)")
        assert len(selected) == len(WORDS)
        status = loc("#st-status").inner_text()
        if naming == "camera" and not any(selected):
            assert "没有合适素材" in status, status
        page.close()

        # Single-task rough cut on the exact same library. Use ideal solid-color
        # reference shots, testing separately with and without filename filters.
        task = upload(c, base, "import", "reference.mp4", video)
        task_url = base + "/api/tasks/" + task["id"]
        send(c, task_url + "/analyze", json={"scene_threshold": .15, "min_shot_seconds": .4})
        for _ in range(200):
            task = c.get(task_url, timeout=10).json()
            if task.get("analysis"):
                break
            time.sleep(.1)
        shots = task["analysis"]["shots"]
        assert len(shots) == 7, len(shots)

        def matches(keywords):
            rows = send(c, task_url + "/match-materials", json={
                "expected_updated_at": task["updated_at"],
                "choices": [dict(index=s["index"], material_id=None, keyword=w)
                            for s, w in zip(shots, keywords)]})
            return [r["material_id"] for r in rows]

        def measure(ids):
            values = [truth.get(v) for v in ids]
            return {"filled": sum(bool(v) for v in ids),
                    "correct": sum(w == v for w, v in zip(WORDS, values)), "observed": values}

        return {"studio_words": measure(selected), "rough_words": measure(matches(WORDS)),
                "rough_no_words": measure(matches([""] * 7))}


def timing_run(exe):
    with workspace() as tmp, server(exe, Path(tmp)) as (c, base):
        root = Path(tmp)
        fixtures(root)
        task = upload(c, base, "import", "source.mp4", (root / "source.mp4").read_bytes())
        pic = upload(c, base, "materials", "still.png", (root / "still.png").read_bytes())
        url = base + "/api/studio/timelines"
        p = send(c, url, json={"kind": "task", "id": task["id"]})
        url += "/" + p["id"]
        script = ("1\n00:00:00,000 --> 00:00:00,800\n第一句\n\n"
                  "2\n00:00:01,000 --> 00:00:02,000\n第二句\n\n"
                  "3\n00:00:02,500 --> 00:00:03,000\n第三句\n")
        layer = dict(start=75, frames=15, content=dict(
            kind="overlay", media={"material": pic["id"]}, width=25, x=100, y=0))
        before = send(c, url, json=dict(revision=1, ops=[
            dict(op="import_srt", srt=script), dict(op="layer", item=layer)]))
        ops = send(c, url + "/suggest", json=dict(
            revision=2, clip=1, playhead=0, prompt="剪掉第2句"))["ops"]
        after = send(c, url, json=dict(revision=2, ops=ops))
        # Test a possible fix using existing ops only, without modifying the product.
        manual = send(c, url, json=dict(revision=3, ops=[
            dict(op="layer", index=1, item=dict(layer, start=45))]))
        result = {}
        for name, state in (("before", before), ("cut", after), ("manual_realign", manual)):
            text = next(x for x in state["transcript"] if x["text"] == "第三句")
            picture = state["timeline"]["layers"][0]
            result[name] = {"main_frames": state["frames"], "line3_frame": text["start"],
                            "overlay_frame": picture["start"], "delta": picture["start"] - text["start"]}
        for name, state in (("cut", after), ("manual_realign", manual)):
            # Re-open as an immutable copy so that each preview is rendered with its own revision.
            copy = send(c, base + "/api/studio/timelines", json=dict(kind="import", timeline=state["timeline"]))
            preview = c.post(base + "/api/studio/timelines/" + copy["id"] + "/preview",
                             json=dict(revision=copy["revision"]), timeout=90)
            preview.raise_for_status()
            path = root / (name + ".mp4")
            path.write_bytes(preview.content)
            check(path, 90, (640, 360))
            # Gold has high R, the main track's right side is teal.
            result[name]["gold_visible_at_1.7s_2.7s"] = [
                color_at(path, t, 560, 44)[0] > 180 for t in (1.7, 2.7)]
        return result


def aspect_run(exe, browser, via_editor=False):
    """Observe whether the storyboard survives a direction-page aspect change."""
    with workspace() as tmp, server(exe, Path(tmp)) as (c, base):
        page = browser.new_page(viewport={"width": 1440, "height": 960})
        page.set_default_timeout(30000)
        page.route("**/*", lambda route: route.continue_() if route.request.url.startswith(
            base + "/") else route.abort())
        dialogs = []

        def reject(dialog):
            dialogs.append(dialog.type)
            dialog.dismiss()

        page.on("dialog", reject)
        loc = page.locator
        page.goto(base)
        loc('[data-st="example"]').click()
        loc("#st-audition [data-play]").wait_for()
        loc("#st-audition [data-dismiss]").first.click()
        loc("[data-scene=line]").first.fill("保留这句旁白")
        loc("[data-bind=subtitles]").check()

        def observe():
            state = page.evaluate("JSON.parse(localStorage.getItem('frameflow.studio.v1'))")
            scenes = (state.get("plan") or {}).get("scenes", [])
            return {"aspect": state["aspect"], "scenes": len(scenes),
                    "line_kept": bool(scenes and scenes[0]["line"] == "保留这句旁白"),
                    "material_links": sum(bool(x.get("material_id")) for x in scenes)}

        before = observe()
        assert before["material_links"] == 7 and before["line_kept"]
        if via_editor:
            loc('#st-body [data-st="timeline"]').click()
            loc('#ed-aspect').wait_for()
            api = base + "/api/studio/timelines"
            uid = c.get(api).json()[0]["id"]
            def project():
                return c.get(api + "/" + uid).json()["timeline"]
            source = project()
            with page.expect_response(lambda r: r.url == api + "/" + uid and r.request.method == "POST"):
                loc("#ed-aspect").select_option("square")
            page.reload()
            changed = project()
            page.close()
            return dict(before=source["aspect"], after=changed["aspect"], clips=len(changed["clips"]),
                        all_clips_identical=source["clips"] == changed["clips"],
                        line_kept=changed["clips"][0].get("caption") == "保留这句旁白")
        loc('#st-body [data-st="back"]').click()
        loc("[data-bind=aspect]").wait_for()
        back = observe()
        loc("[data-bind=aspect]").select_option("square")
        after = observe()
        page.reload()
        loc("[data-bind=aspect]").wait_for()
        refresh = observe()
        material_count = len(c.get(base + "/api/materials").json()["items"])
        page.close()
        return dict(before=before, back=back, after=after, refresh=refresh,
                    native_dialogs=dialogs, library_count=material_count)


def main(exe):
    with tempfile.TemporaryDirectory() as tmp, sync_playwright() as pw:
        folder = Path(tmp)
        browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER") or (
            "msedge" if os.name == "nt" else None), headless=True)
        try:
            pictures = []
            for i, rgb in enumerate(COLORS):
                path = folder / ("%d.png" % i)
                ff("-f", "lavfi", "-i", "color=c=0x%02x%02x%02x:s=320x180" % rgb,
                   "-frames:v", "1", path)
                pictures.append(path.read_bytes())
            ff("-framerate", "1", "-start_number", "0", "-i", folder / "%d.png",
               "-r", "30", "-c:v", "libx264", "-pix_fmt", "yuv420p", folder / "ref.mp4")
            video = (folder / "ref.mp4").read_bytes()
            results = {mode: library_run(exe, browser, mode, pictures, video)
                       for mode in ("camera", "descriptive", "misleading")}
            aspect = aspect_run(exe, browser)
            alternate = aspect_run(exe, browser, via_editor=True)
        finally:
            browser.close()
    print(json.dumps({"material": results, "timing": timing_run(exe), "aspect": aspect, "editor": alternate},
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())

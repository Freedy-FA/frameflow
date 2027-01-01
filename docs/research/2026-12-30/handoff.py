"""Compare a task, a storyboard and a project copy using the same generated source.

python -X utf8 docs/research/2026-12-30/handoff.py <binary> <new.json> [--named]
"""
from array import array
import hashlib
import json
import os
from pathlib import Path
import sys

from reproduce import check, color_at, ff, fixtures, send, server, upload, workspace


def preview(c, api, project, root, sound):
    response = c.post(api + "/" + project["id"] + "/preview",
                      json={"revision": project["revision"]}, timeout=90)
    response.raise_for_status()
    path = root / "check.mp4"
    path.write_bytes(response.content)
    check(path, 120, (640, 360), sound)
    t = project["timeline"]
    result = dict(track_volume=[clip["volume"] for clip in t["clips"]],
                  captions=[clip["caption"] for clip in t["clips"]],
                  description=t["description"], tags=t["tags"], has_audio_stream=sound)
    if sound:
        pcm = array("h", ff("-ss", "0.1", "-i", path, "-t", "0.5",
                           "-ar", "48000", "-ac", "1", "-f", "s16le", "-"))
        result["first_tone_hz_approx"] = 2 * sum(x < 0 <= y for x, y in zip(pcm, pcm[1:]))
    result["right_rgb_at_3s"] = color_at(path, 3, 500, 90)
    return result


def branch_ui(c, base, stage, replacement):
    """Save a named version in the web UI, reopen it, branch and swap only the second clip."""
    from playwright.sync_api import sync_playwright
    api = base + "/api/studio/timelines"
    old = api + "/" + stage["id"]
    with sync_playwright() as pw:
        b = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER") or (
            "msedge" if os.name == "nt" else None), headless=True)
        try:
            page = b.new_page(viewport={"width": 1440, "height": 940}, locale="zh-CN")
            page.set_default_timeout(22000)
            page.route("**/*", lambda r: r.continue_() if r.request.url.startswith(base + "/") else r.abort())
            errors = []
            page.on("pageerror", lambda exc: errors.append(str(exc)))
            el = page.locator

            def open_versions():
                page.goto(base)
                el(".st-heading [data-editor]").click()
                el(f'[data-ed="open"][data-id="{stage["id"]}"]').click()
                el('#timeline-editor [data-ed="versions"]').click()
                el("#ed-version-name").wait_for()

            open_versions()
            el("#ed-version-name").fill("已审")
            el("#ed-save-version [type=submit]").click()
            el("[data-saved]").filter(has_text="已审").wait_for()
            page.reload()
            open_versions()
            with page.expect_response(lambda r: r.url == api and r.request.method == "POST") as created:
                el('[data-ed="branch-version"]').click()
            new = created.value.json()
            assert new["id"] != stage["id"]
            branch = api + "/" + new["id"]
            page.wait_for_function("document.querySelector('#ed-version')?.textContent.endsWith('v1')")
            el(".ed-part").nth(1).click()
            with page.expect_response(lambda r: r.url == branch and r.request.method == "POST"):
                el("article[data-source]").filter(has_text="next.mp4").locator('[data-ed="replace"]').click()
            page.wait_for_function("document.querySelector('#ed-version')?.textContent.endsWith('v2')")
            page.reload()
            saved = c.get(old, timeout=15).json()
            copy = c.get(branch, timeout=15).json()
            assert copy["timeline"]["clips"][1]["media"] == {"material": replacement["id"]}
            assert saved["timeline"] == stage["timeline"] and saved["versions"][0]["name"] == "已审"
            assert not errors
            return dict(version_reopened=True, original_intact=True, new_id=True,
                        clip_1_unchanged=copy["timeline"]["clips"][0] == stage["timeline"]["clips"][0],
                        clip_2_replaced=True, title=copy["timeline"]["title"],
                        captions=[x["caption"] for x in copy["timeline"]["clips"]],
                        volumes=[x["volume"] for x in copy["timeline"]["clips"]],
                        description=copy["timeline"]["description"], tags=copy["timeline"]["tags"])
        finally:
            b.close()


def run(exe, named=False):
    with workspace() as temp, server(exe, Path(temp)) as (c, base):
        root = Path(temp)
        fixtures(root)
        ff("-f", "lavfi", "-i", "color=c=purple:s=480x270:r=30:d=4",
           "-f", "lavfi", "-i", "sine=f=660:duration=4:sample_rate=48000",
           "-c:v", "libx264", "-c:a", "aac", root / "next.mp4")
        first = (root / "source.mp4").read_bytes()
        task = upload(c, base, "import", "first.mp4", first)
        material = upload(c, base, "materials", "first.mp4", first)
        new = upload(c, base, "materials", "next.mp4", (root / "next.mp4").read_bytes())
        api = base + "/api/studio/timelines"
        data = {"sha256": hashlib.sha256(exe.read_bytes()).hexdigest()}
        src = send(c, api, json={"kind": "task", "id": task["id"]})
        data["task"] = preview(c, api, src, root, True)
        plan = dict(title="第一期", description="第一期的说明", tags=["第一期"],
                    scenes=[dict(seconds=2, start=i * 2, visual="第一期的画面", keyword="旧线索",
                                 line=line, material_id=material["id"])
                            for i, line in enumerate(("固定开场", "第一期结论"))])
        for sub in (False, True):
            stage = send(c, api, json=dict(kind="storyboard", subtitles=sub, aspect="landscape", plan=plan))
            data["storyboard_" + ("on" if sub else "off")] = preview(c, api, stage, root, False)
        if named:
            data["named_version_ui"] = branch_ui(c, base, stage, new)
        clone = send(c, api, json=dict(kind="import", timeline=stage["timeline"]))
        assert clone["id"] != stage["id"] and clone["timeline"] == stage["timeline"]
        url = api + "/" + clone["id"]
        changed = send(c, url, json=dict(revision=1, ops=[
            dict(op="set", clip=2, media={"material": new["id"]})]))
        data["swap_only"] = preview(c, api, changed, root, False)
        fixed = send(c, url, json=dict(revision=2, ops=[
            dict(op="set", clip=1, volume=100),
            dict(op="set", clip=2, volume=100, caption="第二期结论")]))
        data["manual_audio_caption"] = preview(c, api, fixed, root, True)
        assert data["swap_only"]["right_rgb_at_3s"] != data["storyboard_on"]["right_rgb_at_3s"]
        assert fixed["timeline"]["clips"][0]["media"] == stage["timeline"]["clips"][0]["media"]
        data["original_unchanged"] = c.get(api + "/" + stage["id"]).json()["timeline"] == stage["timeline"]
        with workspace() as empty, server(exe, Path(empty)) as (other, endpoint):
            copy = other.post(endpoint + "/api/studio/timelines", timeout=20,
                              json=dict(kind="import", timeline=fixed["timeline"]))
            data["import_to_empty_library"] = dict(status=copy.status_code)
        return data


if __name__ == "__main__":
    dest = Path(sys.argv[2])
    assert not dest.exists()
    result = run(Path(sys.argv[1]).resolve(), "--named" in sys.argv[3:])
    with dest.open("x", encoding="utf8") as f:
        json.dump(result, f, indent=2, ensure_ascii=False)
        f.write("\n")

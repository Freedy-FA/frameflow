"""Use the embedded whiteboard sample in the browser, without a model or outside media."""

import os
import sys
import tempfile
from pathlib import Path

from analysis_revision import prepare
from editor_smoke import check, ff, server
from playwright.sync_api import sync_playwright


def exercise(page, c, root, base, output):
    page.set_default_timeout(20000)
    at = page.locator
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))

    def offline(route):
        url = route.request.url
        if not url.startswith(base + "/") or url.endswith(("/plan", "/style", "/generate", "/accounts")):
            errors.append(url)
            route.abort()
        else:
            route.continue_()

    def ready():
        page.wait_for_function("!document.querySelector('#st-body').inert")
        assert not errors, errors
        assert not at("#st-status[data-error=true]:visible").count(), at("#st-status").text_content()

    def capture(name, selector):
        for width in [390, 1440]:
            page.set_viewport_size({"width": width, "height": 990})
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth+1"), (name, width)
            assert at(selector).evaluate("el=>el.scrollWidth<=el.clientWidth+1"), (name, width)
            if output:
                page.screenshot(path=output / f"{name}-{width}.png")

    def click(action):
        at(f"#st-body [data-st={action}]").first.click()
        ready()

    def values(name):
        return at(f"[data-scene={name}]").evaluate_all("els=>els.map(e=>e.value)")

    page.route("**/*", offline)
    page.goto(base)
    at(".sk-pick").filter(has_text="火柴人").click()
    at("[data-st=stickman-example]").wait_for()
    capture("skill", "#st-body")
    library = base + "/api/materials"
    studio = base + "/api/studio"
    assert c.get(library).json()["items"] == []
    click("quick")
    at("[data-scene=line]").first.fill("保留我写的开头")
    click("stickman-fill")
    ids = values("material_id")
    assert len(set(ids)) == 6 and all(ids) and values("line")[0] == "保留我写的开头"
    # A second fill keeps an intentional replacement and the rest of the draft.
    at("[data-scene=material_id]").first.select_option(ids[-1])
    at("[data-scene=material_id]").nth(1).select_option("")
    click("stickman-fill")
    assert values("material_id") == [ids[-1], *ids[1:]]
    assert values("line")[0] == "保留我写的开头"
    assert not at("#st-final-rights").is_checked()

    def sample():
        at("[data-library]:visible").first.click()
        at("#st-filter").fill("stickman")
        at("#st-catalog [data-sk=sample]").wait_for()
        capture("catalog", "#st-skills")
        at("#st-catalog [data-sk=sample]").click()
        ready()

    page.once("dialog", lambda d: d.dismiss())
    sample()
    assert values("line")[0] == "保留我写的开头"
    page.once("dialog", lambda d: d.accept())
    sample()
    assert values("material_id") == ids and all(values("line"))
    assert values("line")[0] != "保留我写的开头"
    assert at("[data-bind=subtitles]").is_checked() and not at("[data-bind=voice]").is_checked()
    assert len(c.get(library).json()["items"]) == 6 and not c.get(base + "/api/tasks").json()
    assert not at("#st-final-rights").is_checked()
    before = values("line")
    page.reload()
    at("[data-scene=material_id]").first.wait_for()
    page.wait_for_function("document.querySelectorAll('.st-slide video').length===6")
    assert values("material_id") == ids and values("line") == before
    capture("board", "#st-body")
    click("timeline")
    at("#ed-version").wait_for()
    pid = c.get(studio + "/timelines").json()[0]["id"]
    project = studio + "/timelines/" + pid
    p = c.get(project).json()
    clips = p["timeline"]["clips"]
    assert [v["media"]["material"] for v in clips] == ids
    assert [v["caption"] for v in clips] == before
    assert [v["frames"] for v in clips] == [75, 75, 60, 75, 105, 90]
    assert [v["markers"][0]["at"] for v in clips] == [18, 26, 16, 29, 85, 24]
    at("#ed-media [data-pick]").first.click()
    selected = at("#ed-media [aria-pressed=true][data-pick]").get_attribute("data-pick")
    at("[data-ed=stickman]").click()
    page.wait_for_function("document.getElementById('ed-search').value==='火柴人'")
    assert at("#ed-media [aria-pressed=true][data-pick]").get_attribute("data-pick") == selected
    assert at("#ed-media [data-pick]").evaluate_all("els=>els.map(e=>e.dataset.pick)") == ids
    assert c.get(project).json()["revision"] == p["revision"]
    capture("timeline", ".ed-bank")
    at("[data-ed=close]:visible").first.click()

    at("#st-final-rights").check()
    click("produce")
    at(".st-finish video").wait_for(timeout=90000)
    task = next(t for t in c.get(base + "/api/tasks").json() if t.get("production"))
    assert task["production"]["local_only"] and not task["production"]["voice"]
    assert task["production"]["subtitles"] and not task.get("deliveries")
    check(root / task["file_path"], 480, (1080, 1920), False)
    # All six original clips leave this paper margin clear. Verify the actual
    # subtitle pixels on the export, including a change at every cut.
    band = ff(
        "-i",
        root / task["file_path"],
        "-vf",
        "select='eq(n,40)+eq(n,110)+eq(n,180)+eq(n,250)+eq(n,335)+eq(n,435)',"
        "crop=1080:180:0:1510,scale=270:45,format=gray",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-",
    )
    size = 270 * 45
    masks = {bytes(v < 150 for v in band[i : i + size]) for i in range(0, len(band), size)}
    assert len(band) == size * 6 and len(masks) == 6 and all(sum(m) > 40 for m in masks)
    if output:
        (output / "sample.mp4").write_bytes((root / task["file_path"]).read_bytes())

    # Use an existing shot and a custom keyword. Adding the pack doesn't pick
    # a new clip, mutate the keyword or save a shot plan.
    ref, material = prepare(root, c, base)
    page.reload()
    at("[data-action=materials]").first.click()
    at(f'[data-do=select][data-id="{material["id"]}"]').click()
    at("#shot-keyword").fill("现有关键词")
    at("[data-do=stickman]").click()
    page.wait_for_function("document.querySelector('#material-status').textContent.includes('已入库')")
    assert at("#shot-keyword").input_value() == "现有关键词"
    assert material["name"] in at(".material-card.picked").inner_text()
    assert at(".material-card video[controls]").count() == 6
    assert at(".material-card video").evaluate_all("els=>els.map(el=>el.src.split('/').at(-2))") == ids
    # Some test browsers lack an H.264 decoder. Exercise playback where supported.
    video = at(".material-card video").nth(4)
    if video.evaluate("""v=>v.canPlayType('video/mp4; codecs="avc1.640028"')"""):
        video.evaluate("v=>v.play()")
        page.wait_for_function("document.querySelectorAll('.material-card video')[4].currentTime>0.1")
        video.evaluate("v=>v.pause()")
        assert video.evaluate("v=>[v.videoWidth, v.videoHeight]") == [1080, 1920]
    capture("picker", "#material-editor")
    at("[data-do=stickman]").click()
    assert at("#shot-keyword").input_value() == "现有关键词"
    assert at(".material-card").count() == 1 and at(".material-card.picked").count() == 1
    at("#shot-keyword").fill("")
    assert at(".material-card").filter(has_text="火柴人").count() == 6
    assert not c.get(base + "/api/tasks/" + ref["id"]).json().get("shot_plan")
    assert not errors, errors
    print(
        "PASS: Skill, partial fill, preserved choices, reload, 6 cues, cutaways and 480-frame captioned export"
    )


if __name__ == "__main__":
    output = Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None
    if output:
        output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as tmp, sync_playwright() as pw:
        root = Path(tmp)
        with server(Path(sys.argv[1]).resolve(), root) as (session, url):
            b = pw.chromium.launch(headless=True, channel=os.getenv("FRAMEFLOW_BROWSER"))
            page = b.new_page(viewport={"width": 1440, "height": 990})
            try:
                exercise(page, session, root, url, output)
            except Exception:
                if output:
                    page.screenshot(path=output / "failed.png")
                raise
            finally:
                b.close()

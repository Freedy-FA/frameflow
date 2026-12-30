"""Make a standalone X/Y demo in an empty directory and decode the actual exports.

python tests/episode_workshop.py <binary> <unpacked trial kit> <new directory>
Uses only the synthetic workshop kit. The preselected evidence is from its answer key.
"""
from array import array
import hashlib
import json
import os
from pathlib import Path
from statistics import pstdev
import sys
import zipfile

from playwright.sync_api import sync_playwright
from editor_smoke import check, ff, server
from episodes import post


def frames_with_gold(path, x, y):
    pixels = ff("-i", path, "-vf", f"crop=6:6:{x}:{y},scale=1:1,format=rgb24", "-f", "rawvideo", "-")
    return [i for i, (r, g, b) in enumerate(zip(pixels[::3], pixels[1::3], pixels[2::3]))
            if r > 226 and 162 < g < 236 and b < 150]


def check_audio(path, blocks):
    pcm = array("h", ff("-i", path, "-map", "0:a:0", "-ar", "8000", "-ac", "1", "-f", "s16le", "-"))
    # Ensure that each five-second block contains audible material.
    levels = [int(pstdev(pcm[i*40000:(i+1)*40000])) for i in range(blocks)]
    assert min(levels) > 120, levels


def upload(c, base, path, name=None):
    with path.open("rb") as f:
        r = c.post(base+"/api/materials", files={"file": (name or path.name, f)},
                   data={"rights_confirmed": "true"}, timeout=60)
    assert r.ok, r.text[:300]
    return {"material": r.json()["id"]}


def previous(c, base, kit):
    media = upload(c, base, kit/"参考/上期参考.mp4", "01 · 待处理 · 参考.mp4")
    script = (kit/"参考/上期.srt").read_text(encoding="utf-8-sig")
    studio = base+"/api/studio/"
    p = post(c, studio+"episodes", title="01 · 栖木清单 · 待处理", video=media, srt=script)
    url = studio+"timelines/"+p["id"]
    post(c, url, revision=1, ops=[
        dict(op="slice_at", clip=1, points=[150, 450, 750]),
        dict(op="glossary", terms=[{"from": "栖目清单", "to": "栖木清单"}]),
        dict(op="copywriting", description="待处理，剩下三条。", tags=["待处理"])])
    p = post(c, url, revision=2, version=dict(action="save", name="栏目起点 · 四段剪法"))
    return p, script


def verify_export(c, base, root, job, expected, p):
    t = c.get(base+"/api/tasks/"+job).json()
    assert t["stage"] == "ready" and not t.get("deliveries") and not t.get("publish_manifest")
    aspect = t["edit"]["timeline"]["aspect"]
    assert t["edit"]["timeline"] == dict(p["timeline"], aspect=aspect)
    assert t["edit"]["revision"] == p["revision"] and t["edit"]["project_id"] == p["id"]
    path = root/t["file_path"]
    size = (1080, 1920 if aspect == "vertical" else 1080)
    check(path, 1050, size)
    check_audio(path, 7)
    gold = frames_with_gold(path, 576, size[1]//2+30)
    assert gold == list(range(510, 540)), (aspect, len(gold), gold[:6], gold[-6:])
    handoff = base+"/api/studio/edits/"+job+"/handoff/"
    raw = c.get(handoff+"subtitles.srt").content
    assert raw.decode("utf-8-sig").strip().replace("\r", "") == expected
    shots = c.get(handoff+"shots.tsv").content.decode("utf-8-sig")
    assert "配画\t1\t450\t540" in shots
    assert c.get(handoff+"project.json").json() == t["edit"]
    return dict(task=job, aspect=aspect, path=t["file_path"], frames=1050, size=size,
                audio_blocks=7, subtitles=7, feedback_frames=[gold[0], gold[-1]],
                sha256=hashlib.sha256(path.read_bytes()).hexdigest())


def exercise(page, c, base, kit, root, old, reference, key):
    number, label, count, answer, start = {
        "X": ("02", "已完成", "六条", "C021", 23),
        "Y": ("03", "已星标", "八条", "C116", 7)
    }[key]
    name = f"{number} · 栖木清单 · {label}"
    api = base+"/api/studio/"
    source = kit/key
    video = upload(c, base, source/"本期主片.mp4", f"{number} · {label} · 口播.mp4")
    still = upload(c, base, source/"示意图.png", f"{number} · 示意图.png")
    for path in sorted(source.glob("C*.mp4")):
        media = upload(c, base, path)
        if path.stem == answer:
            # X is too wide: the old first-five-seconds fallback dropped the result.
            # Y marks just the result. Add two seconds of lead-in without rewriting it.
            mark = post(c, api+"excerpts", media=media, start=(20 if key=="X" else 9)*30,
                        end=(start+3)*30, note=label)
    el = page.locator
    def button(action):
        el(f'#timeline-editor [data-ed="{action}"]').first.click()
    def version(n):
        page.wait_for_function("""n=>document.querySelector('#ed-version')?.textContent.endsWith('v'+n)
            && !document.querySelector('#timeline-editor').hasAttribute('aria-busy')""", arg=n)
    def snap(stage):
        page.screenshot(path=root/"checks"/f"{key}-{stage}.png")

    page.goto(base)
    el("[data-start=episode]").click()
    el("#ep-base").select_option(old["id"])
    el("#ep-version").select_option(str(old["versions"][0]["revision"]))
    el("#ep-title").fill(name)
    el("#ep-video").select_option("material/"+video["material"])
    el("#ep-srt").set_input_files(source/"初稿.srt")
    el("#ep-rights").check()
    if key=="X":
        el("#ep-save-start summary").click()
        el("#ep-start-name").fill("栖木清单 · 四段口播")
        el("#ep-pin").click()
        el("#ep-favorite option").nth(1).wait_for(state="attached")
        assert len(c.get(api+"timelines").json())==1
        el("#ep-close").click()
        page.reload()
        el("[data-start=episode]").click()
        el("#ep-favorite").select_option(index=1)
        el("#ep-version option[value='2']").wait_for(state="attached")
        page.wait_for_function("()=>document.querySelector('#ep-version').value==='2'")
        assert el("#ep-title").input_value()==el("#ep-video").input_value()==el("#ep-srt").input_value()==""
        assert not el("#ep-rights").is_checked()
        snap("start")
        el("#ep-title").fill(name)
        el("#ep-video").select_option("material/"+video["material"])
        el("#ep-srt").set_input_files(source/"初稿.srt")
        el("#ep-rights").check()
    el("#ep-submit").click()
    el("#ep-summary").wait_for()
    assert "8 句" in el("#ep-summary").inner_text()
    snap("review")
    el("#ep-submit").click()
    version(1)
    url = api+"timelines/"+page.url.split("/")[-1]
    p = c.get(url).json()
    assert p["based_on"]["id"] == old["id"] and p["id"] != old["id"]
    assert not p["timeline"]["layers"] and not p["timeline"]["tags"] and not p["timeline"]["description"]
    assert all(v["media"] == video and v["mix"]["source"] == video for v in p["timeline"]["clips"])
    el("#ed-terms summary").click()
    button("proof")
    el(".ed-plan").wait_for()
    snap("proof")
    button("apply-suggestion")
    version(2)
    post(c, url, revision=2, ops=[dict(op="layer", item=dict(start=600, frames=90, content=dict(
        kind="overlay", media=still, width=90, x=50, y=50)))])
    page.reload()
    version(3)
    button("transcript")
    el('[data-sentence="3"]').check()
    button("cut-lines")
    el(".ed-plan").wait_for()
    snap("remove")
    button("apply-suggestion")
    version(4)
    rough = c.get(url).json()
    assert rough["frames"] == 1050 and rough["timeline"]["layers"][0]["start"] == 450
    el('[data-ed=evidence][data-line="4"]').click()
    el("#ep-evidence video").first.wait_for()
    assert answer in el(".ep-options article").first.inner_text()
    card=el(".ep-options article").first
    use=card.locator("[data-use]")
    if key=="X":
        assert use.is_disabled()
        card.locator("[data-align=end]").click()
        assert card.locator("[data-in]").input_value()=="21"
        card.locator("[data-accept]").check()
        assert use.is_enabled()
        card.locator("[data-in]").fill("19")
        assert use.is_disabled() and not card.locator("[data-accept]").is_checked()
        card.locator("[data-in]").fill("23")
        card.locator("[data-accept]").check()
    else:
        card.locator(".ep-trim summary").click()
        card.locator("[data-align=pad]").click()
        assert card.locator("[data-in]").input_value()=="7"
        card.locator("[data-out]").fill("9.5")
        assert use.is_disabled()
        card.locator("[data-out]").fill("10")
    assert use.is_enabled() and "90 帧" in card.locator(".ep-used").inner_text()
    page.set_viewport_size({"width":390,"height":840})
    assert el("#ep-evidence").evaluate("d=>d.scrollWidth<=d.clientWidth+1 && d.querySelector('.ep-options').scrollWidth<=d.querySelector('.ep-options').clientWidth+1")
    for selector in ["[data-play-range]", "[data-in]", "[data-out]", "[data-use]"]:
        target=card.locator(selector)
        target.scroll_into_view_if_needed()
        assert target.evaluate("""el=>{const r=el.getBoundingClientRect();
            return r.left>=0&&r.right<=innerWidth&&r.top>=0&&r.bottom<=innerHeight&&
                el.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2))}"""),selector
    card.locator("[data-play-range]").scroll_into_view_if_needed()
    snap("match-phone")
    page.set_viewport_size({"width":1440,"height":960})
    card.locator("[data-play-range]").click()
    page.wait_for_function("t=>document.querySelector('#ep-evidence video').currentTime>t+0.15",arg=start)
    page.wait_for_function("()=>document.querySelector('#ep-evidence video').paused",timeout=8000)
    assert abs(card.locator("video").evaluate("v=>v.currentTime")-start-3)<0.05
    snap("match")
    el("[data-use]").first.click()
    button("compare-plan")
    el("#ed-compare .ed-return").wait_for()
    snap("compare")
    el("#ed-compare .ed-return").click()
    button("apply-suggestion")
    version(5)
    button("deliver")
    el("#ed-fields details summary").click()
    el("#ed-copy [name=description]").fill(f"筛选{label}的任务，结果是{count}。")
    el("#ed-copy [name=tags]").fill("栖木清单,"+label)
    el("#ed-copy button").click()
    version(6)
    button("versions")
    el("#ed-version-name").fill(label+" · 核对版")
    el("#ed-save-version button").click()
    version(7)
    p = c.get(url).json()
    expected = reference.strip().replace("待处理", label).replace("三条", count)
    assert p["timeline"]["layers"][0]["content"]["in_frame"] == start*30
    assert mark in c.get(api+"excerpts").json()
    visible = dict(p["timeline"])
    assert visible.pop("terms") == [{"from":"栖目清单","to":"栖木清单"}]
    assert not any(w in json.dumps(visible,ensure_ascii=False) for w in ("待处理","三条","栖目"))
    button("deliver")
    el('[name=extra-aspect][value=square]').check()
    el("#ed-rights").check()
    button("export")
    el(".ed-export-row .ed-link").nth(1).wait_for(timeout=240000)
    snap("exports")
    tasks = el(".ed-export-row [data-ed=to-task]").evaluate_all("rows=>rows.map(r=>r.dataset.id)")
    assert len(tasks)==2 and c.get(url).json()==p
    with page.expect_download() as event:
        el(".ed-all-exports [data-handoff=zip]").click()
    bundle=root/"checks"/f"{key}-handoff.zip"
    event.value.save_as(bundle)
    with zipfile.ZipFile(bundle) as z:
        assert len(z.namelist())==10 and z.testzip() is None
        for task in tasks:
            render=c.get(base+"/api/tasks/"+task).json()
            folder=render["edit"]["timeline"]["aspect"]+"/"
            assert z.read(folder+"video.mp4")== (root/render["file_path"]).read_bytes()
            assert json.loads(z.read(folder+"project.json"))==render["edit"]
            assert z.read(folder+"subtitles.srt").decode("utf-8-sig").strip().replace("\r","")==expected
    assert c.get(api+"timelines/"+old["id"]).json()==old
    button("close")
    outputs = [verify_export(c, base, root, task, expected, p) for task in tasks]
    assert {x["aspect"] for x in outputs} == {"vertical", "square"}
    print(key, name, "35 s × 2, checked full decode, 7 cues, audio and frames 510–539", flush=True)
    return p, outputs


def run(app, kit, root):
    root.mkdir(parents=True, exist_ok=False)
    (root/"checks").mkdir()
    report = dict(binary_sha256=hashlib.sha256(app.read_bytes()).hexdigest(), exercises={})
    with server(app, root, "./data") as (c, base), sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER","msedge" if os.name=="nt" else "chromium"))
        page = browser.new_page(locale="zh-CN", viewport={"width":1440, "height":960})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        def intercept(route):
            url = route.request.url
            if url.startswith("blob:") or (url.startswith(base+"/") and not url.endswith(
                ("/style","/plan","/generate","/dispatch","/publish","/produce"))):
                route.continue_()
            else:
                errors.append(url)
                route.abort()
        page.route("**/*", intercept)
        old, reference = previous(c,base,kit)
        report["first"] = old["id"]
        try:
            for key in ("X","Y"):
                old, outputs = exercise(page,c,base,kit,root,old,reference,key)
                report["exercises"][key] = dict(project=old["id"],revision=old["revision"],outputs=outputs)
            assert not errors, errors
        except Exception:
            page.screenshot(path=root/"checks/failure.png")
            print(errors, page.locator("#ed-message,#new-episode [role=status],#ep-evidence [role=status]").all_text_contents())
            raise
        finally:
            browser.close()
    with server(app, root, "./data") as (c, base):
        api = base+"/api/studio/"
        assert len(c.get(api+"timelines").json())==3 and len(c.get(api+"excerpts").json())==2
        assert c.get(api+"episode-starts").json()[0]["setup"]["source"]["id"]==report["first"]
        x,y=report["exercises"].values()
        mixed=[x["outputs"][0]["task"],y["outputs"][1]["task"]]
        assert c.post(api+"edits/handoff.zip",json={"tasks":mixed}).status_code==400
        for row in report["exercises"].values():
            assert c.get(api+"timelines/"+row["project"]).json()["revision"]==row["revision"]
    (root/"checks/verified.json").write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding="utf-8")


if __name__ == "__main__":
    run(*(Path(x).resolve() for x in sys.argv[1:]))

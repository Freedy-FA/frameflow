"""Verify animated overlay positions, timing after cuts and real decoded pixels."""
from pathlib import Path
import sys
import tempfile
import time

from editor_precision import prepare
from editor_smoke import check, ff, fixtures, server


def pixels(path, width=640, height=360):
    data = ff("-i", path, "-vf", "scale=320:180,format=rgb24", "-an", "-f", "rawvideo", "-")
    assert len(data) == 120 * 320 * 180 * 3, (len(data), width, height)

    def rgb(frame, x, y):
        p = ((frame * 180 + y) * 320 + x) * 3
        return tuple(data[p:p+3])

    return rgb


def run(root, c, base):
    url, p, img, _ = prepare(root, c, base)

    def post(suffix="", status=200, **payload):
        resp = c.post(url + suffix, json=dict(revision=p["revision"], **payload), timeout=150)
        assert resp.status_code == status, resp.text[:200] if not resp.ok else resp.status_code
        if suffix == "/preview":
            path = root / "animation.mp4"
            path.write_bytes(resp.content)
            check(path, 120, (640, 360))
            return pixels(path)
        return resp.json()

    def suggest(prompt, **extra):
        return post("/suggest", prompt=prompt, clip=1, playhead=4, **extra)

    # Build and retime the same editable push-in without touching the project.
    split = [dict(op="split", clip=1, at=80)]
    plan = suggest("第1段推近回落到160%；第 2 段套用第 1 段运镜", prior=split)
    assert [o["op"] for o in plan["ops"]] == ["split", "paste_keys", "paste_keys"]
    assert plan["ops"][1]["keys"] == plan["ops"][2]["keys"]
    clips = post(dry_run=True, ops=plan["ops"])["timeline"]["clips"]
    for clip, at in zip(clips, [39, 19]):
        assert clip["zoom"] == clip["motion"]["zoom"] == 100
        assert clip["keys"][7] == dict(at=at, camera=dict(zoom=160, x=50, y=50))
    # The red stripe narrows as the centered crop gets closer, then returns.
    rgb = post("/preview", ops=plan["ops"])
    for frame in (0, 79, 80, 119):
        assert rgb(frame, 90, 80)[0] > 200, frame
    for frame in (39, 99):
        assert rgb(frame, 90, 80)[0] < 40, frame
    push = suggest("平滑推近到140%")["ops"][0]
    assert push["keys"][-1] == dict(at=119, camera=dict(zoom=140, x=50, y=50))
    for prompt in ("第2段套用第1段运镜", "第1段套用第0段运镜", "推近回落到301%",
                   "平滑推近到99%", "第1段平滑推近；第1段推近回落"):
        suggest(prompt, prior=split, status=400)
    assert c.get(url).json() == p
    print("Editable smooth motion, cross-clip retiming, rendered peaks and collision guards passed")

    marks = [dict(op="mark", clip=1, at=i, text="场景"+str(i)) for i in [0, 31, 119]]
    plan = suggest("按标记生成章节", prior=marks)
    assert [(o["start"], o["frames"]) for o in plan["ops"][3:]] == [(0, 31), (31, 75), (119, 1)]
    draft = post(ops=plan["ops"], dry_run=True)
    assert draft["timeline"]["layers"][0]["content"]["plate"] == "moss"
    assert [l["animation"]["enter"] for l in draft["timeline"]["layers"]] == ["top"]*3
    titles = suggest("片头标题 银河；第1段章节标题 第一章；人物条 小李；重点标注 注意")
    assert [o["preset"] for o in titles["ops"]] == ["opening", "chapter", "lower_third", "highlight"]
    assert [o["start"] for o in titles["ops"]] == [4, 0, 4, 4]
    assert c.get(url).json() == p
    print("Four editable presets, clip targeting and marker-to-chapter proposals passed")
    pip = dict(start=10, frames=61, content=dict(kind="overlay", media=img, width=20,
               x=75, y=30, opacity=80), animation=dict(enter="left", exit="bottom",
               enter_frames=12, exit_frames=10))
    ops = [dict(op="layer", item=pip),
           dict(op="title", start=15, frames=61, preset="highlight", text="frameflow")]
    p = post(ops=ops)
    rgb = post("/preview")
    # Resting rectangle at (192, 35), 64x64. Half-way in it must be
    # 9.6 pixels to the left. Its alpha multiplies the layer's 80% opacity.
    levels = [rgb(i, 210, 53)[0] for i in [9, 10, 16, 22, 60, 65, 70, 71]]
    print("Overlay red throughout entrance, hold and exit", levels, flush=True)
    assert max(levels[0:2]+levels[6:]) < 16 and min(levels[3:5]) > 175, levels
    assert all(78 < levels[i] < 130 for i in (2, 5)), levels
    assert rgb(16, 186, 56)[0] > 78 and rgb(22, 186, 56)[0] < 25
    assert rgb(60, 213, 36)[0] > 170 and rgb(65, 213, 36)[0] < 30
    assert rgb(65, 213, 101)[0] > 70
    def stripe(get, i):
        return max(get(i, x, y)[0] for y in range(90, 135) for x in range(126, 160))
    title = [stripe(rgb, i) for i in [15, 21, 29, 66, 71, 75]]
    print("Title red through both fades", title, flush=True)
    assert max(title[0], title[-1]) < 35 and min(title[2:4]) > 215, title
    assert 90 < title[1] < 190 and 65 < title[4] < 185, title
    split = [dict(op="layer_split", index=2, at=55),
             dict(op="layer_split", index=1, at=5)]
    after = post("/preview", ops=split)
    for frame in range(8, 78):
        for x,y in [(186, 56), (210, 53), (213, 36), (213, 101)]:
            assert abs(rgb(frame, x, y)[0]-after(frame, x, y)[0]) < 18, (frame,x,y)
        assert abs(stripe(rgb, frame)-stripe(after, frame)) < 20, frame
    assert c.get(url).json() == p
    print("Split inside both animations preserves per-frame compositing", flush=True)
    p = post(ops=split)
    task = post("/export", rights_confirmed=True)
    for _ in range(600):
        task = c.get(base+"/api/tasks/"+task["id"]).json()
        if task["stage"] != "rendering":
            break
        time.sleep(.25)
    assert task["stage"] == "ready", task.get("last_error")
    movie = root / task["file_path"]
    check(movie, 120, (1920,1080))
    real = pixels(movie,1920,1080)
    for i in range(8, 78):
        assert abs(real(i, 210, 53)[0]-rgb(i, 210, 53)[0]) < 20, i
        assert abs(stripe(real, i)-stripe(rgb, i)) < 30, i
    assert task["edit"]["timeline"] == p["timeline"]
    print("Preview and 1080p export match across animated edges. Snapshot retained")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        fixtures(root)
        with server(Path(sys.argv[1]).resolve(), root) as (session, origin):
            run(root, session, origin)

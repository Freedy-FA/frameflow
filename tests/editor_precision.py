"""Decode the edited frames and mix. Uses isolated fixtures and local test tones."""
from array import array
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from editor_smoke import check, color_at, ff, fixtures, server


def amplitude(samples, at, hz=710, rate=48000):
    offset = int(at*rate)
    block = samples[offset:offset+rate//10]
    assert len(block) == rate//10
    a = sum(v*math.sin(i*hz*math.tau/rate) for i, v in enumerate(block))
    b = sum(v*math.cos(i*hz*math.tau/rate) for i, v in enumerate(block))
    return round(2*math.hypot(a, b)/len(block))


def audio(path):
    return array("h", ff("-i", path, "-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "-"))


def prepare(root, c, base):
    api = base + "/api/"
    timelines = api + "studio/timelines"

    def upload(route, name):
        with open(root / name, "rb") as f:
            fields = {"rights_confirmed": "true"} if route != "studio/music" else {}
            if route == "import":
                fields["title"] = "联动帧校验"
            r = c.post(api + route, data=fields, files={"file": f}, timeout=30)
            assert r.ok, r.text
            return r.json()["id"]

    task = upload("import", "source.mp4")
    img = {"material": upload("materials", "still.png")}
    music = {"music": upload("studio/music", "beep.wav")}
    r = c.post(timelines, json={"kind": "task", "id": task})
    assert r.ok, r.text
    p = r.json()
    url = timelines + "/" + p["id"]
    return url, p, img, music


def shot_fixture(root,c,base):
    target = root / "shots.mp4"
    ff("-f","lavfi","-i","color=c=red:s=320x180:r=30:d=1",
       "-f","lavfi","-i","color=c=green:s=320x180:r=30:d=1",
       "-f","lavfi","-i","color=c=blue:s=320x180:r=30:d=1",
       "-filter_complex","[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]",
       "-map","[v]","-c:v","libx264","-pix_fmt","yuv420p",target)
    with target.open("rb") as f:
        r=c.post(base+"/api/materials",data=dict(rights_confirmed="true"),files={"file":f})
    assert r.ok,r.text
    return {"material":r.json()["id"]}


def framing_checks(root, c, url, revision):
    def preview(ops, name):
        r = c.post(url+"/preview", json=dict(revision=revision, ops=ops),timeout=90)
        assert r.ok,r.text[:400]
        path = root / (name+".mp4")
        path.write_bytes(r.content)
        check(path, 120, (360,640))
        return path

    base = [dict(op="canvas", aspect="vertical")]
    black = preview(base + [dict(op="set",clip=1,fit="contain")],"letterbox")
    assert max(color_at(black, .3, 120, 60)) < 5
    assert color_at(black, .3, 40, 320)[0] > 220
    assert color_at(black, .3, 310, 320)[0] < 30
    blurred = preview(base + [dict(op="set",clip=1,fit="blur",mirror=True),
        dict(op="split",clip=1,at=60),dict(op="set",clip=2,transition="dissolve",
        motion=dict(x=60,y=60,zoom=120))],"mirrored")
    assert color_at(blurred, .3, 310, 320)[0] > 220
    assert color_at(blurred, .3, 40, 320)[0] < 30
    for at in [.3, 2.7]:
        assert color_at(blurred,at,120,60)[1] > 40
    print("Portrait black bars, mirrored subject, soft fill, transition and motion decoded")


def scene_checks(root,c,base):
    m=shot_fixture(root,c,base)
    api=base+"/api/studio"
    data=dict(media=m,start=10,end=80)
    scan=c.post(api+"/timeline-source/scenes",json=data)
    assert scan.ok,scan.text
    assert scan.json()["scenes"]==[dict(start=10,end=30),dict(start=30,end=60),dict(start=60,end=80)],scan.text
    for bad in [dict(start=85),dict(end=91),dict(threshold=0),dict(minimum=11)]:
        assert c.post(api+"/timeline-source/scenes",json={**data,**bad}).status_code==400
    doc=dict(title="自动分镜",aspect="landscape",clips=[dict(media=m,in_frame=10,frames=35,speed=200)])
    p=c.post(api+"/timelines",json=dict(kind="import",timeline=doc)).json()
    url=api+"/timelines/"+p["id"]
    r=c.post(url+"/suggest",json=dict(clip=1,playhead=0,revision=1,prompt="识别镜头"))
    assert r.ok,r.text
    assert r.json()["ops"]==[dict(op="slice_at",clip=1,points=[10,25])],r.text
    assert c.get(url).json()==p
    q=c.post(url,json=dict(revision=1,ops=r.json()["ops"])).json()
    assert [(v["in_frame"],v["frames"]) for v in q["timeline"]["clips"]]==[(10,10),(30,15),(60,10)]
    print("Detected exact 30/60 frame cuts in a selected range and at 2x")


def run(root, c, base):
    scene_checks(root,c,base)
    url, p, img, music = prepare(root, c, base)
    framing_checks(root,c,url,p["revision"])
    def post(suffix="", code=200, **body):
        r = c.post(url+suffix, json=dict(revision=p["revision"], **body), timeout=120)
        assert r.status_code == code, (r.status_code, r.text[:500])
        if code != 200:
            return r
        if suffix in ["/preview", "/mix"]:
            path = root / ("preview.mp4" if suffix == "/preview" else "mix.m4a")
            path.write_bytes(r.content)
            return path
        return r.json()

    def suggest(prompt, **kw):
        return post("/suggest", clip=1, playhead=15, prompt=prompt, **kw)

    assert c.get(url+"/music/"+music["music"]).status_code == 404
    srt = ("1\n00:00:00,000 --> 00:00:01,000\nRed\n\n2\n00:00:01,200 --> 00:00:02,000\nPause\n\n"
           "3\n00:00:02,000 --> 00:00:04,000\nGreen\n")
    p = post(ops=[
        dict(op="import_srt", srt=srt),
        dict(op="layer", item=dict(start=0, frames=120, content=dict(
            kind="sound", media=music, volume=70, repeat=True, duck=True))),
        dict(op="layer", item=dict(start=0, frames=120, content=dict(
            kind="overlay", x=100, y=0, width=20, opacity=50, media=img))),
        dict(op="layer", item=dict(start=75, frames=30, locked=True, content=dict(
            kind="text", text="Locked", size=48, x=50, y=50))),
    ])
    assert c.get(url+"/music/"+music["music"], headers={"Range":"bytes=0-31"}).status_code == 206
    assert c.get(url+"/music/"+music["music"], headers={"X-Frameflow":""}).status_code == 403
    voice = dict(kind="sound", media=p["timeline"]["clips"][0]["media"], volume=100, voice=True)
    narration = [dict(op="set", clip=1, volume=0),
                 dict(op="layer", item=dict(start=30, frames=30, content=voice))]
    samples = audio(post("/mix", ops=narration))
    level = [amplitude(samples, at) for at in (.3, 1.5, 3.5)]
    assert level[1] < .6*min(level[0],level[2]) and min(level[0],level[2]) > 1500, level
    assert amplitude(samples,1.5,390)>1800
    post(ops=[dict(op="layer", item=dict(start=0,frames=30,content=dict(voice, duck=True)))],code=400)
    print("Narration ducks music and releases before the end", level)
    post(ops=[dict(op="layer_trim", index=3, left=1, right=1)], code=400)
    post("/suggest", clip=1, playhead=0, prompt="全片去静音", silence=dict(min_ms=200, edge_ms=110), code=400)
    post("/suggest", clip=1, playhead=0, prompt="剪掉第1、99句", code=400)
    first = suggest("只保留第1、3句", ripple=True)
    assert first["after"] == 90
    second = suggest("全片闪白；金色字幕；第1段推近到140%", prior=first["ops"])
    assert second["after"] == 90 and len(second["ops"]) == 4
    exact = post(ops=second["ops"], dry_run=True)
    assert exact["timeline"]["clips"][1]["transition"] == "fade_white"
    assert exact["timeline"]["layers"][1]["content"]["in_frame"] == 60
    assert exact["timeline"]["layers"][-1]["start"] == 75
    assert suggest("剪掉第1到2句")["after"] == 66
    assert suggest("标记 开场")["ops"][0]["at"] == 15
    phrases="1\n00:00:00,000 --> 00:00:00,500\n嗯。\n\n2\n00:00:00,500 --> 00:00:01,000\n说重点\n\n3\n00:00:01,000 --> 00:00:02,000\n说重点！\n\n4\n00:00:02,000 --> 00:00:03,000\n呃，等等。\n"
    concise=suggest("精简口播",prior=[dict(op="import_srt",srt=phrases)])
    assert concise["ops"][-1]["ranges"]==[dict(start=0,end=15),dict(start=30,end=60)]
    assert c.get(url).json() == p

    speech = suggest("全片去静音", ripple=True, silence=dict(min_ms=400, threshold_db=-45, edge_ms=100))
    a = speech["ops"][0]["ranges"][0]
    assert abs(a["start"]-33) <= 2 and abs(a["end"]-57) <= 2, a
    mix = post("/mix")
    info = json.loads(subprocess.check_output(["ffprobe","-v","error","-show_streams","-of","json",mix]))
    assert len(info["streams"]) == 1 and info["streams"][0]["codec_type"] == "audio"
    levels = [amplitude(audio(mix), at) for at in (.5, 1.8, 2.4)]
    print("Sidechain 710 Hz before, pause, after", levels)
    assert levels[1] > max(levels[0], levels[2]) * 1.5 and min(levels) > 100, levels
    # The source and ducking control arrive in differently sized blocks.
    # A nominally correct duration can hide a truncated, zero-padded tail.
    baseline = audio(mix)
    for _ in range(3):
        samples = audio(post("/mix"))
        assert samples == baseline, "same revision produced different samples"
    assert amplitude(baseline, 3.895) > 300
    # A short bed must stop, while the longer main track stays audible.
    short_bed = [dict(op="layer_trim", index=1, left=0, right=95)]
    short_mix = audio(post("/mix", ops=short_bed))
    assert amplitude(short_mix, 3.895) < 80 and amplitude(short_mix, 3.895, 390) > 1000
    print("Repeated ducked mixes have identical samples, including the final 100 ms")

    motion = [dict(op="keyframe", clip=1, at=at, camera={"zoom":170, "x":x, "y":50})
              for at,x in [(30,100),(60,0),(90,100)]]
    motion += [dict(op="caption_style", style=dict(preset="box", size=64, bottom=20)),
               dict(op="set", clip=1, grade=dict(brightness=3, contrast=4, saturation=-3))]
    out = post("/preview", ops=motion)
    check(out, 120, (640,360))
    colors = [color_at(out, at, 35, 150) for at in (0, 1, 2, 3)]
    print("Three knots", colors)
    assert colors[0][0] > 190 and colors[1][0] < 50 and colors[2][0] > 190 and colors[3][0] < 50
    over = color_at(out, 1, 595, 55)
    assert 80 < over[0] < 180 and over[1] > 125, over
    preview_levels = [amplitude(audio(out), at) for at in (.5, 1.8, 2.4)]
    assert max(abs(a-b) for a,b in zip(preview_levels, levels)) < 80, preview_levels
    assert c.get(url).json() == p
    dense = [dict(op="keyframe",clip=1,at=k*4,camera={"zoom":120+k,"x":80 if k%2 else 10,"y":2*k})
             for k in range(1,25)]
    check(post("/preview", ops=dense), 120, (640,360))
    before = p
    p = post(ops=motion+speech["ops"])
    assert p["frames"] == speech["after"]
    assert len(p["timeline"]["layers"]) == 5
    assert p["timeline"]["layers"][1]["content"]["in_frame"] == a["end"]
    assert p["timeline"]["layers"][4]["locked"]
    assert p["timeline"]["clips"][1]["keys"][0]["at"] == 60-a["end"]
    post("/export", rights_confirmed=False, code=400)
    task = post("/export", rights_confirmed=True)
    for _ in range(500):
        task = c.get(base + "/api/tasks/" + task["id"]).json()
        if task["stage"] != "rendering":
            break
        time.sleep(.2)
    assert task["stage"] == "ready", task["last_error"]
    movie = root / task["file_path"]
    check(movie, p["frames"], (1920,1080))
    assert task["edit"]["timeline"] == p["timeline"]
    assert color_at(movie, .1, 1750, 200)[0] in range(80,180)
    after = p
    p = post(history="undo")
    assert p["timeline"] == before["timeline"]
    p = post(history="redo")
    assert p["timeline"] == after["timeline"]
    p = post(ops=[dict(op="layer_control",index=i,hidden=True) for i in range(1,6)] +
                 [dict(op="set",clip=i,volume=0) for i in [1,2]])
    post("/mix",code=400)
    check(post("/preview"), p["frames"], (640,360), False)
    post("/preview",ops=[dict(op="keyframe",clip=1,at=9999,camera=None)],code=400)
    assert c.get(url).json() == p
    print("Precision edits, proposals, audio-only mix, visibility and full 1080p decode passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        fixtures(root)
        with server(Path(sys.argv[1]).resolve(), root) as (session, origin):
            run(root, session, origin)

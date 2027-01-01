"""Exercise independent episode cuts, actual media, durable drafts and frozen handoff."""
import json
from io import BytesIO
from pathlib import Path
import sys
import tempfile
import time
import uuid
import zipfile

from editor_smoke import server, fixtures, check, ff, color_at
from editor_precision import amplitude, audio, prepare, shot_fixture


SCRIPT = """1
00:00:00,000 --> 00:00:01,000
打开栖木青单

2
00:00:01,000 --> 00:00:02,000
拉上窗帘

3
00:00:02,000 --> 00:00:03,000
再次查看
"""


def post(c, url, status=200, **values):
    r = c.post(url, json=values, timeout=90)
    assert r.status_code == status, (r.url, r.status_code, r.text[:600])
    return r.json()


def previous(root, c, base):
    url, p, img, music = prepare(root, c, base)
    video = p["timeline"]["clips"][0]["media"]
    data = dict(title="第一期 88%", aspect="square", description="旧结论", tags=["旧话题"],
                terms=[{"from": "栖木青单", "to": "栖木清单"}],
                caption_style=dict(preset="gold", bottom=13, size=54, hidden=True),
                clips=[dict(media=img, frames=15, caption="旧片头",
                            markers=[dict(at=1, text="旧标记")], mix=dict(task=video["task"], in_frame=0)),
                       dict(media=video, frames=37, caption="旧例子", look="soft"),
                       dict(media=video, frames=35, caption="旧数据", look="mono", fit="contain"),
                       dict(media=video, frames=32, caption="旧结果", grade={"contrast": 22}),
                       dict(media=img, frames=15, caption="旧片尾")],
                layers=[dict(start=15, frames=20, locked=True,
                             content=dict(kind="overlay", media=img, x=0, y=0, width=77)),
                        dict(start=0, frames=20, content=dict(kind="text", text="旧年份", x=2, y=2, size=30)),
                        dict(start=0, frames=20, content=dict(kind="sound", media=music, volume=100, voice=True))])
    previous = post(c, base+"/api/studio/timelines", kind="import", timeline=data)
    url = base+"/api/studio/timelines/"+previous["id"]
    post(c, url, revision=1, version=dict(action="save", name="栏目定稿"))
    final = post(c, url, revision=2, ops=[dict(op="canvas", aspect="landscape", title="另一次剪辑")])
    return url, final, img, video


def run(root, c, base):
    before, old, img, video = previous(root, c, base)
    cut = shot_fixture(root, c, base)
    prefix = base+"/api/studio/"
    outlines = c.get(before+"/outline").json()
    assert outlines["current"]["aspect"] == "landscape" and outlines["versions"][0]["cut"]["aspect"] == "square"
    episodes = prefix+"episodes"
    origin = dict(id=old["id"], revision=3, version=1)
    starts=prefix+"episode-starts"
    setup=dict(name="周更栏目",source=origin,aspect="vertical",pacing="sentences",
               intro=1,outro=1,reset_style=False,reset_terms=True,guide_overlays=True)
    assert c.get(starts).json()==[]
    for overrides,code in [({"source":dict(id=old["id"],revision=3)},400),
                           ({"source":dict(origin,revision=2)},409),
                           ({"intro":5},400),({"name":" "},400),({"aspect":"wrong"},400),
                           ({"bookend_audio":True},422),({"video":video},422)]:
        assert c.post(starts,json=dict(setup,**overrides)).status_code==code
    preset=post(c,starts,**setup)[0]
    assert preset["setup"]==setup
    post(c,starts,400,**setup)
    assert c.get(starts).json()==[preset] and c.get(before).json()==old
    create = dict(source=origin, title="第二期", video=video, srt=SCRIPT, intro=1, outro=1)
    count = len(c.get(prefix+"timelines").json())
    check_info = post(c, episodes, dry_run=True, **create)
    assert check_info["frames"] == 150 and check_info["offset"] == 15
    assert check_info["guides"] == 0
    hinted = post(c, episodes, dry_run=True, guide_overlays=True, **create)
    assert hinted["guides"] == 1 and hinted["transcript"] == check_info["transcript"]
    assert check_info["audible"] and check_info["transcript"][0]["start"] == 15
    assert [v["frames"] for v in check_info["clips"]] == [15, 30, 30, 60, 15]
    for failure, code in [({"srt": SCRIPT.replace("03,000", "05,000")}, 400),
                          ({"source": dict(origin, revision=2)}, 409),
                          ({"source": dict(origin, version=24)}, 400),
                          ({"intro": 5}, 400), ({"title": "  "}, 400)]:
        post(c, episodes, code, **{**create, **failure})
    assert len(c.get(prefix+"timelines").json()) == count
    fresh = post(c, episodes, **create)
    url = prefix+"timelines/"+fresh["id"]
    t = fresh["timeline"]
    assert fresh["id"] != old["id"] and fresh["based_on"] == origin and fresh["undo"] == 0
    assert t["aspect"] == "square" and t["caption_style"]["preset"] == "gold" and not t["caption_style"]["hidden"]
    assert t["terms"] and not t["description"] and not t["tags"] and not t["layers"]
    assert "旧" not in json.dumps(t, ensure_ascii=False)
    assert "mix" not in t["clips"][0] and t["clips"][0]["volume"] == 0
    assert [c["mix"]["in_frame"] for c in t["clips"][1:-1]] == [0, 30, 60]
    assert t["clips"][2]["fit"] == "contain" and t["clips"][3]["grade"]["contrast"] == 22
    assert t["clips"][3]["in_frame"] == 60
    result = post(c, url, revision=1, ops=[dict(op="set", clip=4, media=img),
        dict(op="edit_line", line=1, text="打开栖木清单"),
        dict(op="copywriting", description="本期简介", tags=["新话题"])])
    assert result["timeline"]["clips"][2] == t["clips"][2]
    assert result["timeline"]["clips"][3]["mix"] == t["clips"][3]["mix"]
    assert post(c, url, revision=2, history="undo")["timeline"] == t
    post(c, url, revision=3, history="redo")
    post(c, url+"/export", 400, revision=4, aspect="unknown", rights_confirmed=True)
    post(c, url+"/export", 400, revision=4, aspect="vertical", rights_confirmed=False)
    post(c, url+"/export", 409, revision=3, aspect="vertical", rights_confirmed=True)
    exported = post(c, url+"/export", revision=4, rights_confirmed=True)
    alternate = post(c, url+"/export", revision=4, rights_confirmed=True, aspect="vertical")
    assert "source_aspect" not in exported["edit"] and alternate["edit"]["source_aspect"]=="square"
    assert alternate["edit"]["timeline"] == dict(result["timeline"],aspect="vertical")
    assert c.get(url).json()["revision"]==4 and c.get(url).json()["timeline"]==result["timeline"]
    post(c, url, revision=4, ops=[dict(op="edit_line", line=2, text="后续变动")])
    task_url = base+"/api/tasks/"+exported["id"]
    for _ in range(400):
        task = c.get(task_url).json()
        if task["stage"] != "rendering":
            break
        time.sleep(.25)
    assert task["stage"] == "ready", task.get("last_error")
    for _ in range(400):
        alt = c.get(base+"/api/tasks/"+alternate["id"]).json()
        if alt["stage"] != "rendering":
            break
        time.sleep(.25)
    assert alt["stage"] == "ready",alt.get("last_error")
    check(root/alt["file_path"],150,(1080,1920))
    handoff = prefix+"edits/"+alt["id"]+"/handoff/"
    assert c.get(handoff+"project.json").json() == alternate["edit"]
    assert "square" in c.get(handoff+"review.txt").text
    assert "后续变动" not in c.get(handoff+"subtitles.srt").text
    assert c.get(handoff+"missing.txt").status_code == 400
    bundle = prefix+"edits/handoff.zip"
    for invalid in ([], [alt["id"],alt["id"]], [video["task"]], [task["id"]]*4):
        post(c,bundle,400,tasks=invalid)
    grouped = c.post(bundle,json={"tasks":[alt["id"],task["id"]]})
    assert grouped.ok and grouped.headers["Content-Type"] == "application/zip"
    assert grouped.headers["X-Frameflow-Handoff-Tasks"] == alt["id"] + "," + task["id"]
    assert grouped.headers["X-Frameflow-Include-Sources"] == "false"
    with zipfile.ZipFile(BytesIO(grouped.content)) as z:
        assert z.testzip() is None and len(z.namelist()) == 14
        for render in (alt,task):
            folder = render["edit"]["timeline"]["aspect"]+"/"
            assert z.read(folder+"video.mp4") == (root/render["file_path"]).read_bytes()
            for sidecar in ("subtitles.srt","review.txt","shots.tsv","markers.tsv","audio.tsv","project.json"):
                item = c.get(prefix+"edits/"+render["id"]+"/handoff/"+sidecar)
                assert item.headers["X-Frameflow-Handoff-Tasks"] == render["id"]
                assert item.headers["X-Frameflow-Include-Sources"] == "false"
                assert z.read(folder+sidecar) == item.content
    assert not c.get(task_url).json().get("publish_manifest")
    assert not alt.get("publish_manifest") and not alt.get("deliveries")
    dest = root/task["file_path"]
    check(dest, 150, (1080,1080))
    samples = audio(dest)
    assert amplitude(samples, .1, 390) < 30 and amplitude(samples, .7, 390) > 400
    assert amplitude(samples, 1.7, 390) < 30 and amplitude(samples, 2.8, 390) > 400
    assert color_at(dest, 2.8, 300, 400)[0] > 200
    m = post(c, task_url+"/publish", platforms=["douyin"], rights_confirmed=True,
             expected_updated_at=task["updated_at"])["publish_manifest"]
    assert set(m["edit_files"]) == {"project.json","shots.tsv","markers.tsv","audio.tsv","review.txt","subtitles.srt"}
    files = {name: c.get(task_url+"/package/"+name) for name in m["edit_files"]}
    assert all(r.ok for r in files.values())
    assert files["project.json"].json()["timeline"] == result["timeline"]
    assert "v4" in files["review.txt"].text and "主轨\t4" in files["shots.tsv"].text
    assert "拉上窗帘" in files["subtitles.srt"].text and "后续变动" not in files["subtitles.srt"].text
    for name in ("project.json","subtitles.srt","shots.tsv","markers.tsv","audio.tsv"):
        assert c.get(prefix+"edits/"+task["id"]+"/handoff/"+name).content == files[name].content
    from_export = dict(id=fresh["id"], revision=4, export=task["id"])
    second=post(c,starts,**dict(setup,name="已导出",source=from_export))
    assert len(second)==2 and second[0]["setup"]["source"]==from_export
    assert c.delete(starts+"/"+preset["id"]).json()==second[:1]
    assert c.get(before).json()==old
    third = post(c, episodes, source=from_export, title="第三期", srt=SCRIPT, pacing="sentences")
    assert third["based_on"] == from_export and len(third["timeline"]["clips"]) == 3
    # Dropping last episode's intro/outro must not turn either into a body shot.
    assert [v["look"] for v in third["timeline"]["clips"]] == ["soft","mono","natural"]
    assert not any(v.get("bookend") for v in third["timeline"]["clips"])
    guided = post(c, episodes, guide_overlays=True, **create)
    assert guided["timeline"]["clips"][1]["markers"] == [{"at":0,"text":"待配画 · 参考上期位置"}]
    assert not guided["timeline"]["layers"]
    assert "旧" not in json.dumps(guided["timeline"],ensure_ascii=False)
    post(c,episodes,400,source=dict(from_export,revision=5),title="错误版本",srt=SCRIPT)
    assert c.get(before).json() == old
    clean = post(c, episodes, source=origin, srt=SCRIPT, title="字幕起步", reset_terms=True, reset_style=True)
    assert clean["frames"] == 90 and not clean["timeline"].get("terms")
    assert all(not clip["volume"] for clip in clean["timeline"]["clips"])
    assert len(clean["assets"]) == 1 and clean["assets"][0]["media"] not in (img,video)
    ff("-f","lavfi","-i","sine=f=810:d=3:r=48000",root/"voice.wav")
    with open(root/"voice.wav","rb") as f:
        voice = c.post(prefix+"narration", files={"file":f}).json()["id"]
    speech = post(c, episodes, title="录音起步", narration=voice, srt=SCRIPT)
    voice_url = prefix+"timelines/"+speech["id"]
    assert c.get(voice_url+"/music/"+voice).ok
    assert c.get(before+"/music/"+voice).status_code == 404
    r = c.post(voice_url+"/preview", json=dict(revision=1, ops=[
        dict(op="excise", ranges=[dict(start=30,end=60)],ripple=True)]))
    assert r.ok, r.text[:200]
    path = root/"voice.mp4"
    path.write_bytes(r.content)
    check(path,60,(360,640))
    assert amplitude(audio(path),1.2,810)>400
    select = prefix+"excerpts"
    post(c,select,400,media=cut,start=70,end=100,note="越界")
    for i in range(4):
        entry = post(c,select,media=cut,start=60+i,end=90,note="窗帘 "+str(i))
    found = c.get(select,params={"q":"拉上窗帘"}).json()
    assert len(found)==3 and found[0]["excerpt"]==entry
    assert not c.get(select,params={"q":"无关镜头"}).json()
    saved = post(c,select,id=entry["id"],revision=entry["revision"],media=cut,start=60,end=90,note="拉上窗帘")
    assert c.delete(select+"/"+entry["id"],json={"revision":entry["revision"]}).status_code==400
    assert c.get(select,params={"q":"拉上窗帘"}).json()[0]["excerpt"]==saved
    # A second tab with an obsolete revision must never overwrite a newer draft.
    drafts=prefix+"drafts"
    group=str(uuid.uuid4())
    data=dict(aspect="square",references=[],report={},plan=dict(scenes=[{}],title="初版",tags=[]))
    first=post(c,drafts,id=str(uuid.uuid4()),group=group,data=data)
    newer=post(c,drafts,id=first["id"],revision=first["revision"],group=group,data=dict(data,topic="新版"))
    fork=post(c,drafts,id=first["id"],revision=first["revision"],group=group,data=data)
    assert fork["forked"] and fork["id"]!=newer["id"]
    assert c.get(drafts+"/"+first["id"]).json()["data"]["topic"]=="新版"
    assert c.delete(drafts+"/"+first["id"],json={"revision":first["revision"]}).status_code==400
    full=post(c,episodes,source=origin,video=video,title="连续镜头",pacing="continuous")
    assert len(full["timeline"]["clips"])==1
    post(c,episodes,400,video=video,title="缺少字幕",pacing="sentences")
    with open(root/"source.mp4","rb") as f:
        take={"material":c.post(base+"/api/materials",files={"file":f},data={"rights_confirmed":"true"}).json()["id"]}
    for original_audio in [False, True]:
        new = post(c,prefix+"timelines",kind="storyboard",aspect="square",subtitles=True,
                   original_audio=original_audio,plan=dict(title="素材原声",scenes=[
                    dict(seconds=1,start=2,visual="试验",keyword="",line="台词",material_id=take["material"])]))
        assert new["timeline"]["clips"][0]["volume"]==(100 if original_audio else 0)
        response=c.post(prefix+"timelines/"+new["id"]+"/preview",json=dict(revision=1))
        assert response.ok
        path.write_bytes(response.content)
        check(path,30,(360,360),original_audio)
        if original_audio:
            assert amplitude(audio(path),.3,390)>400
    return fresh["id"],first["id"]


if __name__=="__main__":
    exe=Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as d:
        root=Path(d)
        fixtures(root)
        with server(exe,root) as (c,base):
            episode,draft=run(root,c,base)
        with server(exe,root) as (c,base):
            assert c.get(base+"/api/studio/timelines/"+episode).json()["based_on"]["version"]==1
            assert c.get(base+"/api/studio/drafts/"+draft).json()["data"]["topic"]=="新版"
            assert len(c.get(base+"/api/studio/excerpts").json())==4
            assert c.get(base+"/api/studio/episode-starts").json()[0]["setup"]["name"]=="已导出"
    print("PASS: independent episodes, revision conflicts, mix, SRT, source cuts, frozen handoff and restart")

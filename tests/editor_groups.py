"""Speech groups, offline Skills and a portable handoff into an empty library."""
import csv
from io import BytesIO
import os
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from zipfile import ZipFile

from editor_smoke import server, fixtures, ff
from editor_precision import prepare
from episodes import post


def srt(rows):
    def stamp(frame):
        ms = (frame*1000+15)//30
        return f"00:{ms//60000:02}:{ms//1000%60:02},{ms%1000:03}"
    return "\n\n".join(f"{i}\n{stamp(a)} --> {stamp(b)}\n{text}"
                       for i, (a, b, text) in enumerate(rows, 1))


def spoken_project(c, base, image):
    # Same cut positions as the reported 26-line vs 18-sentence experiment.
    ends = [84,125,186,232,331,407,488,586,652,701,774,863,952,1045,1158,1200,
            1275,1324,1401,1430,1508,1591,1670,1785,1838,1924]
    words = ["海边的是灯塔","还是船？","拉近看看","原来是白帆！","退回去，再试一次",
             "改用广角","山也入镜了！","所以，这次","哪里变了？","视角不同","我拿出相机",
             "记录下两段视频","先对焦，锁定","然后，按下快门","完成后，记录时间",
             "拍远景时","站在同一处","调节焦距","主体就放大了","近景呢？","你看，背景虚化了",
             "再换回去","还能拍到吗？","这次，保持参数不变","比较画面","完全一样！"]
    display = list(zip([0]+ends[:-1],ends,words,strict=True))
    pairs = {1,8,11,16,18,20,22,25}
    groups = [[n,n+1] if n in pairs else [n] for n in range(1,27) if n-1 not in pairs]
    script = srt([(display[g[0]-1][0],display[g[-1]-1][1],"".join(words[i-1] for i in g))
                  for g in groups])
    timeline = dict(title="海边",aspect="vertical",clips=[
        dict(media=image,frames=end-start) for start,end in
        zip([0,226,481,694,1152,1502,1779],[226,481,694,1152,1502,1779,1924])])
    api=base+"/api/studio/timelines"
    p=post(c,api,kind="import",timeline=timeline)
    url=api+"/"+p["id"]
    p=post(c,url,revision=1,ops=[dict(op="import_srt",srt=srt(display)),
        dict(op="highlights",line=4,words=[dict(start=222,end=231,**{"from":3,"to":5})])])
    assert len(p["transcript"])==26
    return url,p,script,pairs,groups


def dialogue(root, c, base, exe, image):
    url,p,script,pairs,groups=spoken_project(c,base,image)
    assert post(c,url+"/speech-groups",revision=2,script_srt=script)["groups"]==groups
    for bad in (script.replace("白帆","风车"),script.replace("00:00:00,000","00:00:00,100")):
        post(c,url+"/speech-groups",400,revision=2,script_srt=bad)
    def plan(sec, options, status=200):
        return post(c,url+"/suggest",status,revision=2,clip=1,playhead=0,
                    prompt=f"压缩到{sec}秒，必留「白帆」",ripple=True,compact=options)
    locks=dict(script_srt=script,atomic_groups=[[1,2],[6,7]],must_keep=[4])
    for opts in ({},locks):
        for sec in range(15,61):
            result=plan(sec,opts)
            lines=result["ops"][0]["lines"]
            assert lines[:2]==[1,2] and 4 in lines and result["after"]<=30*sec
            assert all((n in lines)==(n+1 in lines) for n in pairs|{6}), (opts,sec,lines)
    by_line=plan(30,{"unit":"lines"})["ops"][0]
    assert by_line["speech"]["unit"]=="lines" and by_line["lines"]==[2,*range(4,15)]
    assert by_line["speech"]["must_keep"]==[4] and by_line["speech"]["max_frames"]==900
    post(c,url,400,revision=2,ops=[dict(by_line,lines=[2])],dry_run=True)
    post(c,url,400,revision=2,ops=[dict(by_line,lines=[1,*by_line["lines"]])],dry_run=True)
    pinned = post(c,url+"/suggest",revision=2,clip=1,playhead=0,prompt="压缩到30秒，必留第4条、第6行")
    assert {1,2,3,4,6,7}.issubset(pinned["ops"][0]["lines"])
    result=plan(30,locks)
    op=result["ops"][0]
    assert result["after"]==881 and op["lines"]==[1,2,3,4,*range(18,27)]
    # In successive time-limited drafts the old line 25 becomes line 12.
    prior=dict(op,speech=dict(op["speech"],must_keep=[4,25]))
    refined=post(c,url+"/suggest",revision=2,clip=1,playhead=0,prompt="压缩到18秒",prior=[prior],ripple=True)
    tighter=refined["ops"][-1]
    assert tighter["speech"]["must_keep"]==[4,12] and {4,12,13}<=set(tighter["lines"])
    assert tighter["speech"]["groups"]==[[1,2],[3],[4],[5,6],[7,8],[9,10],[11],[12,13]]
    assert refined["after"]<=540
    # A compound prompt uses the same draft row numbers as two requests.
    def chained(prompt,options,status=200,prior=None):
        return post(c,url+"/suggest",status,revision=2,clip=1,playhead=0,
                    prompt=prompt,compact=options,prior=prior or [],ripple=True)
    first="压缩到30秒，必留「白帆」"
    second="压缩到18秒"
    compound=chained(first+"；"+second,dict(locks,must_keep=[25]))
    assert compound["ops"]==refined["ops"] and compound["after"]==refined["after"]
    assert chained(first+"；金色字幕；"+second,dict(locks,must_keep=[25]))["ops"][-1]==tighter
    implicit=chained(first+"；"+second,{})["ops"]
    assert implicit[1]["speech"]["must_keep"]==[4]
    moved=chained("把第4句放到开头；压缩到30秒",dict(groups=groups,must_keep=[4]),400)
    assert "重新核对" in moved["error"]
    lines=chained(first+"；"+second,dict(unit="lines",must_keep=[25]))["ops"]
    pins=[lines[0]["lines"].index(n)+1 for n in [4,25]]
    assert lines[1]["speech"]["must_keep"]==pins and set(pins)<=set(lines[1]["lines"])
    assert chained(second,dict(unit="lines"),prior=lines[:1])["ops"]==lines
    chained(first+"；压缩到5秒",dict(locks,must_keep=[25]),400)
    post(c,url+"/suggest",400,revision=2,clip=1,playhead=0,prompt="压缩到5秒",prior=[prior])
    saved=post(c,url+"/trials",revision=2,name="整句复剪",ops=[op],rounds=[dict(end=1,prompt="压缩到30秒")])
    reopened=c.get(url+"/trials/"+saved["id"]).json()
    assert reopened["ops"]==[op] and reopened["preview"]["frames"]==881
    dry=post(c,url,revision=2,ops=[op],dry_run=True)
    assert dry["transcript"]==[dict(row,start=row["start"]-(1043 if n>=18 else 0),
                                   end=row["end"]-(1043 if n>=18 else 0))
                               for n in op["lines"] for row in [p["transcript"][n-1]]]
    assert dry["transcript"]==reopened["preview"]["transcript"]
    for bad in ([1,4],[1,2],[1,2,4,7],list(range(1,27))):
        post(c,url,400,revision=2,ops=[dict(op,lines=bad)],dry_run=True)
    for bad in (dict(groups=[[1,2]]),dict(atomic_groups=[[1,3]]),dict(must_keep=[27]),
                dict(groups=groups,script_srt=script),dict(unit="lines",atomic_groups=[[1,2]])):
        plan(30,bad,400)
    error=plan(5,dict(locks,must_keep=[1,4]),400)["error"]
    assert "1–2" in error and "21 帧" in error and "0.70 秒" in error,error
    path=root/"spoken.srt"
    path.write_text(script,encoding="utf-8-sig")
    cli=[exe.with_name("frameflow"+exe.suffix),"--server",base,"timeline","suggest",p["id"],"2"]
    output=json.loads(subprocess.check_output([*cli,"压缩到30秒，必留「白帆」","--ripple",
        "--script-srt",path,"--group","1,2","--group","6,7","--must-keep","4"]))
    assert output["ops"]==[op]
    assert c.get(url).json()==p


def exchange(root, exe):
    with server(exe,root) as (c,base):
        url,p,image,music=prepare(root,c,base)
        dialogue(root,c,base,exe,image)
        api=base+"/api/studio/"
        movie=p["timeline"]["clips"][0]["media"]
        clips=[dict(media=image,frames=60,mix=dict(task=movie["task"],in_frame=0),
                    markers=[dict(at=15,text="亮灯")]), dict(media=movie,in_frame=60,frames=60,
                    markers=[dict(at=9,text="=复位")])]
        layer=dict(start=0,frames=120,content=dict(kind="sound",media=music,volume=30,
                    repeat=True,audio_role="脚步声"))
        p=post(c,api+"timelines",kind="import",timeline=dict(title="交接",aspect="square",
               clips=clips,layers=[layer]))
        url=api+"timelines/"+p["id"]
        # Keep a 5-frame pause inside an atomic pair and retain source audio positions.
        p=post(c,url,revision=1,ops=[dict(op="set",clip=1,audio_role="口播"),
            dict(op="import_srt",srt=srt([(0,20,"看那里"),(25,45,"亮了吗？"),(60,88,"再试"),(88,120,"结束")]))])
        res=post(c,url+"/suggest",revision=2,clip=1,playhead=0,ripple=True,
                 prompt="压缩到1.5秒，必留「看那里」",compact=dict(groups=[[1,2],[3],[4]]))
        dry=post(c,url,revision=2,dry_run=True,ops=res["ops"])
        assert dry["frames"]==45 and dry["transcript"]==p["transcript"][:2]
        assert dry["timeline"]["layers"][0]["content"]["audio_role"]=="脚步声"
        post(c,url,400,revision=2,ops=[dict(op="set",clip=1,audio_role="x\ty")])
        job=post(c,url+"/export",revision=2,rights_confirmed=True)["id"]
        for _ in range(360):
            t=c.get(base+"/api/tasks/"+job).json()
            if t["stage"]!="rendering":
                break
            time.sleep(.25)
        assert t["stage"]=="ready",t.get("last_error")
        cli=[exe.with_name("frameflow"+exe.suffix),"--server",base]
        args=["study",job,"--local","--source","markers"]
        draft=json.loads(subprocess.check_output([*cli,*args]))
        call=dict(jsonrpc="2.0",id=1,method="tools/call",params=dict(
            name="measure_videos",arguments=dict(references=[job],source="markers")))
        measured=json.loads(subprocess.check_output([exe.with_name("frameflow-mcp"+exe.suffix)],
            env=dict(os.environ,FRAMEFLOW_URL=base),input=(json.dumps(call)+"\n").encode()))
        assert measured["result"]["structuredContent"]==draft
        assert draft["timing"]==[2,2] and draft["markers"][1]==dict(shot=2,offset_frames=9,text="=复位")
        assert draft["rules"]["name"]=="方形 · 2 镜 · 平均 2.00 秒"
        assert subprocess.run([*cli,*args,"--model-consent"],capture_output=True).returncode
        raw=root/"draft.json"
        raw.write_text(json.dumps(draft),encoding="utf8")
        saved=json.loads(subprocess.check_output([*cli,"save-skill",raw,job]))
        assert saved["markers"]==draft["markers"] and saved["aspect"]=="square"
        assert "2 / 9 / =复位" in c.get(api+"skills/"+saved["id"]+"/markdown").text
        post(c,api+"skills",400,rules=draft["rules"],level="timing",aspect="square",
             timing=[2,2],markers=[dict(shot=2,offset_frames=60,text="越界")])
        opts=post(c,api+"skills/measure",references=[job],choices=True)
        assert [s["source"] for s in opts["choices"]]==["timeline","markers"]
        post(c,api+"skills/measure",400,references=[job],source="visual")
        bundle=api+"edits/handoff.zip"
        regular=c.post(bundle,json=dict(tasks=[job])).content
        with ZipFile(BytesIO(regular)) as z:
            assert not any(name.startswith("sources/") for name in z.namelist())
            def table(name):
                return list(csv.reader(z.read("square/"+name).decode("utf-8-sig").splitlines(),delimiter="\t"))
            assert table("markers.tsv")[2]==["2","69","00:00:02,300","'=复位","9"]
            assert table("audio.tsv")[1][2:4]==["口播","T-"+movie["task"][:8]]
            assert table("audio.tsv")[-1][2:4]==["脚步声","A-"+music["music"][:8]]
        archive=c.post(bundle,json=dict(tasks=[job],include_sources=True))
        assert archive.ok
        assert archive.headers["X-Frameflow-Handoff-Tasks"] == job
        assert archive.headers["X-Frameflow-Include-Sources"] == "true"
        with ZipFile(BytesIO(archive.content)) as z:
            assert z.testzip() is None and len([n for n in z.namelist() if n.startswith("sources/")])==3
        legacy = root / "含成片和原件.zip"
        legacy.write_bytes(archive.content)
        offline = json.loads(subprocess.check_output([exe, "--server", "http://127.0.0.1:0",
                                                      "timeline", "relink", legacy, "--dry-run"]))
        assert offline["source_count"] == 3 and not offline["sha256_verified"]
        assert offline["project_id"] == p["id"] and offline["cut_revision"] == 2
        # A readable archive with incompatible metadata must fail after staging
        # the real media, without adding anything to the receiving library.
        damaged=BytesIO()
        with ZipFile(BytesIO(archive.content)) as src, ZipFile(damaged,"w") as dest:
            for entry in src.namelist():
                data=src.read(entry)
                if entry=="square/project.json":
                    snap=json.loads(data)
                    snap["assets"][0]["width"]+=1
                    data=json.dumps(snap).encode()
                dest.writestr(entry,data)
        before=c.post(url+"/mix",json=dict(revision=2)).content
    with server(exe,root,"./relinked") as (c,base):
        api=base+"/api/studio/"
        link=api+"edits/relink?rights_confirmed=true"
        assert c.post(api+"edits/relink",data=archive.content).status_code==400
        for data in [regular,archive.content[:-128],damaged.getvalue()]:
            assert c.post(link,data=data).status_code==400
            assert not list((root/"relinked").glob("relink-*"))
            assert not list((root/"relinked"/"music").glob("*.m4a"))
        assert c.get(api+"timelines").json()==[]
        assert c.get(base+"/api/materials").json()["items"]==[]
        result=c.post(link,data=archive.content)
        assert result.ok,result.text[:300]
        new=result.json()
        assert new["frames"]==120 and new["revision"]==1 and new["id"]!=p["id"]
        assert new["transcript"]==p["transcript"] and new["timeline"]["clips"][0]["audio_role"]=="口播"
        assert not {str(a["media"]) for a in p["assets"]}&{str(a["media"]) for a in new["assets"]}
        url=api+"timelines/"+new["id"]
        assert c.get(url).json()==new
        after=c.post(url+"/mix",json=dict(revision=1)).content
        for name,content in [("before",before),("after",after)]:
            (root/(name+".m4a")).write_bytes(content)
        assert ff("-i",root/"before.m4a","-f","s16le","-")==ff("-i",root/"after.m4a","-f","s16le","-")
        assert not list((root/"relinked").glob("relink-*"))
        post(c,url,revision=1,ops=[dict(op="mark",clip=1,at=20,text="接手")])
    print("PASS: paired dialogue, highlights, roles, local markers, portable source relink and decoded mix")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as d:
        root=Path(d)
        fixtures(root)
        exchange(root,Path(sys.argv[1]).resolve())

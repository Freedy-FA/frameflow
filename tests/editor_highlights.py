"""Validate word timing and exported ASS colors using actual decoded pixels."""
from pathlib import Path
import sys
import tempfile
import time

from editor_smoke import server, check, ff
from editor_story import prepare


def pixels(path):
    # Downscale only after rendering. Detect warm yellow, never the red,
    # green, blue fixture frames, white captions or their drop shadows.
    data = ff("-i", path, "-an", "-vf", "scale=640:360,crop=400:112:120:236,format=rgb24",
              "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
    stride = 400*112*3
    assert len(data) == stride*90
    result=[]
    for n in range(90):
        frame=data[n*stride:(n+1)*stride]
        xs=[(i//3)%400 for i in range(0,stride,3) if frame[i]>170 and frame[i+1]>145 and frame[i+1]-frame[i+2]>60]
        result.append(round(sum(xs)/len(xs)) if len(xs)>28 else None)
    return result


def verify(root,c,base):
    url,original=prepare(root,c,base)
    body=dict(revision=original["revision"])
    def post(suffix="",status=200,**fields):
        r=c.post(url+suffix,json={**body,**fields},timeout=90)
        assert r.status_code==status,r.text[:300] if not r.ok else status
        if suffix=="/preview":
            path=root/"preview.mp4"
            path.write_bytes(r.content)
            check(path,90,(640,360))
            return pixels(path)
        return r.json()

    srt="1\n00:00:00,000 --> 00:00:03,000\nLEFT   RIGHT\n"
    init=[dict(op="import_srt",srt=srt),dict(op="caption_style",style=dict(size=94,bottom=14))]
    words=[{"from":0,"to":4,"start":7,"end":39},{"from":7,"to":12,"start":42,"end":83}]
    timed=dict(op="highlights",line=1,words=words)
    ops=init+[timed,dict(op="split",clip=1,at=23),dict(op="split",clip=2,at=42)]
    for bad in [dict(timed,line=0),dict(timed,words=words[::-1]),
                dict(timed,words=[dict(words[0],end=91)]),dict(timed,words=[dict(words[1],to=13)])]:
        post(status=400,ops=init+[bad])
    draft=post(dry_run=True,ops=ops)
    assert draft["transcript"] == [dict(start=0,end=90,text="LEFT   RIGHT",words=words)]
    assert c.get(url).json()==original
    preview=post("/preview",ops=ops)
    def test(values):
        changes=[(i,v) for i,v in enumerate(values) if i==0 or (v is None)!=(values[i-1] is None)]
        print("Highlight edges and pixel centers",changes,flush=True)
        assert [i for i,_ in changes]==[0,7,39,42,83],changes
        assert all(70<x<180 for x in values[7:39]),values[7:39]
        assert all(220<x<320 for x in values[42:83]),values[42:83]
    test(preview)
    saved=post(ops=ops)
    assert saved["timeline"]==draft["timeline"]
    body["revision"]+=1
    post("/cleanup",400,terms=["RIGHT"],align=True,use_highlights=True)
    mapped=post("/cleanup",terms=["RIGHT"],use_highlights=True)
    assert mapped["ops"][0]["cuts"]==[dict(words[1],line=1)]
    assert not post("/cleanup",terms=["RIGHT"])["ops"]
    assert post("/suggest",prompt="清除逐词高亮",clip=1,playhead=0)["ops"]==[dict(op="highlights",line=1,words=[])]
    post("/suggest",400,prompt="逐词高亮",clip=1,playhead=0)
    assert post("/preview",ops=[dict(op="highlights",line=1,words=[])])==[None]*90
    plain=c.get(url+"/transcript.srt").content.decode("utf-8-sig")
    assert "LEFT RIGHT" in plain and "{" not in plain
    task=post("/export",rights_confirmed=True)
    for _ in range(500):
        task=c.get(base+"/api/tasks/"+task["id"]).json()
        if task["stage"]!="rendering":
            break
        time.sleep(.15)
    assert task["stage"]=="ready",task.get("last_error")
    movie=root/task["file_path"]
    check(movie,90,(1920,1080))
    final=pixels(movie)
    test(final)
    assert all(abs(a-b)<7 for a,b in zip(preview,final) if a is not None)
    assert post(history="undo")["timeline"]==original["timeline"]
    print("Actual highlight frames, split words, plain SRT, preview, Full HD and undo passed.")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as folder:
        root=Path(folder)
        with server(Path(sys.argv[1]).resolve(),root) as (c,base):
            verify(root,c,base)

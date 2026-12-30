"""Render different-aspect cutaways without changing dialogue, captions or duration."""
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import wave
from array import array

from editor_precision import amplitude, audio
from editor_smoke import check, color_at, ff, server
from editor_story import prepare


def footage(root, c, base):
    sources = []
    for name, color, size in [
        ("傍晚灯塔.png", "yellow", "216x384"),
        ("清晨的海岸.png", "magenta", "320x128"),
        ("午后海风.mp4", "cyan", "256x256"),
    ]:
        args = ["-f", "lavfi", "-i", f"color={color}:s={size}:r=30:d=0.6"]
        if name.endswith(".png"):
            args.extend(["-frames:v", "1"])
        else:
            args.extend(["-f", "lavfi", "-i", "sine=f=1200:d=0.6:r=48000", "-c:v", "libx264", "-c:a", "aac"])
        ff(*args, root/name)
        with (root/name).open("rb") as f:
            r = c.post(base+"/api/materials", data={"rights_confirmed":"true"}, files={"file":f}, timeout=60)
        assert r.ok, r.text
        sources.append({"material":r.json()["id"]})
    return sources


def clients(exe, base, p, pool, expected):
    env = dict(os.environ, FRAMEFLOW_URL=base)
    cli = exe.with_name("frameflow"+exe.suffix)
    mcp = exe.with_name("frameflow-mcp"+exe.suffix)
    args = ["timeline", "suggest", p["id"], str(p["revision"]), "按台词配画面",
            "--material", ",".join(m["material"] for m in pool)]
    proposal = json.loads(subprocess.check_output([cli, *args], env=env, timeout=30))
    assert proposal["ops"] == expected
    query = dict(id=p["id"], revision=p["revision"], prompt="按台词配画面", broll=dict(sources=pool))
    request = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name="suggest_edit", arguments=query))
    reply = subprocess.check_output([mcp], input=(json.dumps(request)+"\n").encode(), env=env, timeout=30)
    assert json.loads(reply)["result"]["structuredContent"]["ops"] == expected, reply[:200]
    print("CLI, MCP and the editor agree on all three sources", flush=True)


def pulse_file(root):
    out = root/"pulses.wav"
    with wave.open(str(out), "wb") as wav:
        wav.setparams((1,2,48000,0,"NONE","NONE"))
        signal = array("h",(int(12000*math.sin(math.tau*880*i/48000))
                          if 9600 <= i % 24000 < 12000 else 0 for i in range(48000)))
        if sys.byteorder != "little":
            signal.byteswap()
        wav.writeframes(signal.tobytes())
    return out


def check_accents(root,c,base,url,p,pool):
    with pulse_file(root).open("rb") as f:
        r=c.post(base+"/api/studio/music",files={"file":f},timeout=30)
    assert r.ok,r.text
    music=dict(music=r.json()["id"])
    layer=dict(start=8,frames=78,locked=True,content=dict(kind="sound",media=music,in_frame=3,repeat=True,volume=40))
    prior=[dict(op="split",clip=1,at=44),dict(op="layer",item=layer)]

    def plan(status=200,**kw):
        body=dict(revision=p["revision"],clip=1,playhead=0,prompt="标记重音",prior=prior,accents=dict(index=1,gap=9))
        r=c.post(url+"/suggest",json={**body,**kw},timeout=45)
        assert r.status_code==status,r.text[:300]
        return r.json()

    plan(400,accents=dict(index=2))
    plan(400,accents=dict(gap=0))
    plan(400,prior=[dict(op="layer",item={**layer,"hidden":True})])
    plan(400,prior=[dict(op="layer",item={**layer,"content":dict(layer["content"],voice=True)})])
    unlocked=plan()["ops"]
    positions=[o["at"]+(44 if o["clip"]==2 else 0) for o in unlocked[2:]]
    print("Attacks after 8-frame delay, 3-frame offset and loops",positions,flush=True)
    assert len(positions)==5 and all(abs(a-b)<=1 for a,b in zip(positions,[11,26,41,56,71]))
    keep=plan(prior=prior+[dict(op="mark",clip=1,at=positions[0],text="手动")])
    assert "已有标记" in keep["summary"] and len(keep["ops"])==len(unlocked)
    nonloop=plan(prior=[dict(op="layer",item=dict(layer,frames=26,content=dict(layer["content"],repeat=False)))])
    assert [m["at"] for m in nonloop["ops"][1:]]==positions[:2]
    pairing=plan(prompt="按标记配画面",prior=unlocked,broll=dict(sources=pool[:2]))["ops"][len(unlocked):]
    assert [op["item"]["start"] for op in pairing]==positions
    assert [op["item"]["frames"] for op in pairing]==[b-a for a,b in zip(positions,positions[1:]+[90])]
    assert c.get(url).json()==p
    print("No overwritten marker, disabled layers skipped, sequential marked intervals passed",flush=True)


def run(root, c, base, exe):
    url, p = prepare(root, c, base)
    pool = footage(root, c, base)
    check_accents(root,c,base,url,p,pool)

    def post(path="", status=200, **kw):
        response = c.post(url+path, json=dict(revision=p["revision"], **kw), timeout=120)
        assert response.status_code == status, response.text[:300]
        if path == "/preview":
            media = root/"cover.mp4"
            media.write_bytes(response.content)
            return media
        return response.json()

    def propose(prompt="按台词配画面", status=200, **kw):
        return post("/suggest", status, prompt=prompt, playhead=0, clip=1, broll={"sources":pool, **kw})

    for fields in [dict(lines=[0]),dict(lines=[3,3]),dict(lines=[4]),dict(sources=[]),
                   dict(sources=[pool[0],pool[0]]),dict(sources=[{"music":pool[0]["material"]}])]:
        propose(status=400, **fields)
    propose(status=400, lines=[2], sources=[pool[0]])
    propose("按顺序配画面；删除", status=400)
    post("/suggest", 400, prompt="按台词配画面", clip=1, playhead=0,
         broll=dict(sources=pool), model=True, consent=True)
    selection = propose("按顺序配画面", lines=[3,1], sources=pool[:1], inset=True, fade=True)["ops"]
    assert [op["item"]["start"] for op in selection] == [0,60]
    for op in selection:
        item = op["item"]
        assert item["content"]["media"] == pool[0] and not item["content"].get("cover")
        assert item["animation"]["enter_frames"] == 5
    prop = propose()
    ops = prop["ops"]
    assert [o["item"]["content"]["media"] for o in ops] == [pool[1],pool[2],pool[0]], prop
    assert [o["item"]["frames"] for o in ops] == [30,18,30]
    assert "较短" in prop["summary"]
    clients(exe,base,p,pool,ops)
    draft = post(ops=ops, dry_run=True)
    assert draft["transcript"] == p["transcript"]
    assert draft["timeline"]["clips"] == p["timeline"]["clips"]

    def verify(path, size):
        check(path, 90, size)
        wave = audio(path)
        for i, hz in enumerate([330,550,770]):
            assert amplitude(wave, i+.2, hz) > 1800
            assert amplitude(wave, i+.2, 1200) < 45
        for at, expected in [(0.5,(1,0,1)),(1.3,(0,1,1)),(1.8,(0,0,0)),(2.5,(1,1,0))]:
            for x,y in [(8,8),(size[0]-16, size[1]-16)]:
                rgb = color_at(path,at,x,y)
                assert tuple(int(v>195) for v in rgb) == expected, (at,x,y,rgb)
                if at == 1.8:
                    assert rgb[1] > 100 and rgb[0]+rgb[2] < 35
        print("Full-frame cutaways, short-clip fallback, speech and no extra 1200 Hz", size, flush=True)

    verify(post("/preview", ops=ops), (640,360))
    assert c.get(url).json() == p
    original = p
    p = post(ops=ops)
    assert p["timeline"] == draft["timeline"]
    q = post(ops=[dict(op="assemble", lines=[3,1,3], ripple=True)], dry_run=True)
    assert [l["content"]["media"] for l in sorted(q["timeline"]["layers"],key=lambda l:l["start"])] == [pool[0],pool[1],pool[0]]
    task = post("/export", rights_confirmed=True)
    for _ in range(500):
        task = c.get(base+"/api/tasks/"+task["id"]).json()
        if task["stage"] != "rendering":
            break
        time.sleep(.2)
    assert task["stage"] == "ready", task.get("last_error")
    verify(root/task["file_path"],(1920,1080))
    assert task["edit"]["timeline"] == p["timeline"]
    assert post(history="undo")["timeline"] == original["timeline"]
    print("Reordered/repeated cutaways and single-step undo passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        binary = Path(sys.argv[1]).resolve()
        with server(binary, root) as (session, origin):
            run(root, session, origin, binary)

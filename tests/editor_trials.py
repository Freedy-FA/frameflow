"""Named assistant proposals, text-directed cuts and a restart with no models."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from jsonschema import Draft7Validator
from editor_precision import audio, amplitude
from editor_smoke import server, color_at, check
from editor_story import prepare


def exercise(root, exe):
    with server(exe, root) as (c, base):
        url, original = prepare(root, c, base)
        pid, rev = original["id"], original["revision"]
        env = dict(os.environ, FRAMEFLOW_URL=base)
        cli = [exe.with_name("frameflow"+exe.suffix), "timeline"]
        file = root / "试剪方案.json"

        def run(*args):
            return json.loads(subprocess.check_output([*cli, *args], env=env, timeout=20))

        def rpc(method, **params):
            query = dict(jsonrpc="2.0", id=1, method=method, params=params)
            out = subprocess.check_output([exe.with_name("frameflow-mcp"+exe.suffix)],
                input=(json.dumps(query)+"\n").encode(), env=env, timeout=20)
            value = json.loads(out)["result"]
            assert not value.get("isError"), value
            return value

        schemas = {t["name"]: t["inputSchema"] for t in rpc("tools/list")["tools"]}

        def mcp(tool, **values):
            arguments = {"id":pid, **values}
            Draft7Validator(schemas[tool]).validate(arguments)
            return rpc("tools/call", name=tool, arguments=arguments)["structuredContent"]

        prompt = "压缩到2秒，必留「灯塔」"
        first = run("suggest", pid, str(rev), prompt, "--ripple")
        op = dict(op="assemble", lines=[1,3], padding=0, ripple=True,
                  speech=dict(unit="speech",groups=[[1],[2],[3]],must_keep=[3],max_frames=60))
        assert first["ops"] == [op]
        for lines in ([1,2], [1,2,3]):
            rejected = c.post(url, json=dict(revision=rev, ops=[dict(op, lines=lines)], dry_run=True))
            assert rejected.status_code == 400 and ("必留" if len(lines)==2 else "30 帧") in rejected.json()["error"]
        # Legacy hand-authored assembly and older trials have no budget metadata.
        old = {k:v for k,v in op.items() if k!="speech"}
        assert c.post(url, json=dict(revision=rev,ops=[old],dry_run=True)).json()["frames"]==60
        assert first["after"] == 60 and first["rounds"] == [dict(end=1,prompt=prompt)]
        grouped=mcp("suggest_edit",revision=rev,prompt=prompt,ripple=True,
                    compact=dict(groups=[[1,2],[3]],must_keep=[3]))
        assert grouped["ops"][0]["lines"]==[3]
        assert grouped["ops"][0]["speech"]["groups"]==[[1,2],[3]]
        file.write_text(json.dumps(first), encoding="utf-8-sig")
        move = "把提到“灯塔”的那句放到开头"
        second = run("suggest", pid, str(rev), move, "--prior", file, "--ripple")
        assert second["ops"][-1] == dict(op="move_line", line=2, to_end=False, ripple=True)
        assert mcp("suggest_edit",revision=rev,prompt=move,prior=first["ops"],ripple=True)["ops"] == second["ops"]
        preview = mcp("edit_timeline",revision=rev,ops=second["ops"],dry_run=True)
        assert [l["text"] for l in preview["transcript"]] == ["灯塔亮起来","清晨的海岸"]
        file.write_text(json.dumps(second), encoding="utf-8")
        saved = run("save-trial",pid,str(rev),"灯塔开场",file)
        assert saved["compatible"] and saved["rounds"] == 2
        assert run("trials",pid)["items"] == [saved]
        args = dict(revision=rev,ops=first["ops"],rounds=first["rounds"])
        extra = mcp("save_edit_trial", **args, name="短版")
        assert mcp("read_edit_trials")["items"][0] == extra
        assert mcp("read_edit_trials",trial=extra["id"])["ops"] == first["ops"]
        pair = mcp("compare_edit_trials",a=saved["id"],b=extra["id"])
        assert run("compare-trials",pid,saved["id"],extra["id"]) == pair
        assert pair["alignment"]=="source" and pair["revision"]==rev
        assert pair["rows"]==[dict(source=1,occurrence=1,a=2,b=1),dict(source=3,occurrence=1,a=1,b=2)]
        assert pair["a"]["timeline"]==preview["timeline"] and pair["b"]["trial"]==extra
        assert "prompt" not in json.dumps(pair) and "ops" not in pair["a"]
        def compare(a,b):
            return c.get(url+"/trials/"+a["id"]+"/compare/"+b["id"])

        def temporary(name, ops, revision=rev):
            r=c.post(url+"/trials",json=dict(revision=revision,name=name,ops=ops,
                rounds=[dict(end=len(ops),prompt="本机检查")]))
            assert r.ok,r.text
            return r.json()

        assert compare(extra,extra).status_code==400
        assert compare(extra,dict(id=pid)).status_code==400
        repeated=temporary("双重回放",[
            dict(op="assemble",lines=[2,3,3,1]),
            dict(op="cut_phrases",cuts=[{"line":2,"from":0,"to":2,"start":30,"end":40}]),
            dict(op="excise",ranges=[dict(start=80,end=110)]),
            dict(op="edit_line",line=1,text="灯塔亮起来")])
        delta=compare(extra,repeated).json()
        # Same words from different takes never count as the same source.
        assert delta["rows"]==[dict(source=1,occurrence=1,a=1,b=None),
            dict(source=2,occurrence=1,a=None,b=1),dict(source=3,occurrence=1,a=2,b=2),
            dict(source=3,occurrence=2,a=None,b=3)]
        assert [v["text"] for v in delta["b"]["transcript"]]==["灯塔亮起来","亮起来","灯塔亮起来"]
        assert delta["b"]["transcript"][2]["start"]==50
        split=temporary("分句",[dict(op="split_line",line=2,at=45,offset=2)])
        unmapped=compare(extra,split).json()
        assert unmapped["alignment"]=="untracked" and not unmapped["rows"]
        print("CLI/MCP comparison, corrected text, word cuts, repeat occurrences and fallback passed")
        assert c.get(url).json() == original
        assert len(c.get(base+"/api/studio/timelines").json()) == 1

        for bad in [dict(name=" "),dict(name="灯塔开场"),dict(name="x"*61),
                    dict(rounds=[]),dict(rounds=[dict(end=2,prompt="过界")]),
                    dict(rounds=[dict(end=1,prompt="")]),dict(rounds=first["rounds"]*2),
                    dict(ops=second["ops"]),dict(ops=[dict(op="move_line",line=8,to_end=True)])]:
            r = c.post(url+"/trials",json={"name":"不写入",**args,**bad})
            assert r.status_code==400, (bad,r.text)
        for bad in ["压缩到1秒，必留「灯塔」、「清晨」","把「缺少」放到结尾","剪掉包含「」的句子"]:
            assert c.post(url+"/suggest",json=dict(revision=rev,prompt=bad,clip=1,playhead=0)).status_code==400
        assert c.post(url+"/trials",json={**args,"name":"冲突","revision":1}).status_code==409
        with ThreadPoolExecutor(2) as workers:
            statuses = list(workers.map(lambda _:c.post(url+"/trials",json={**args,"name":"同时保存"}).status_code,range(2)))
        assert sorted(statuses)==[200,400]
        assert c.get(url).json()==original
        print("Two rounds, CLI/MCP, malformed plans, stale writes and simultaneous saves passed")

    with server(exe, root) as (c, base):
        url = base+"/api/studio/timelines/"+pid
        trial = url+"/trials/"+saved["id"]
        plan = c.get(trial).json()
        assert plan["preview"]["timeline"]==preview["timeline"] and plan["rounds"]==second["rounds"]
        assert plan["ops"]==second["ops"]
        p = c.post(url,json=dict(revision=rev,ops=plan["ops"])).json()
        assert p["timeline"]==preview["timeline"] and p["undo"]==original["undo"]+1
        frozen = c.get(trial).json()
        assert frozen["ops"] is None and not frozen["trial"]["compatible"]
        assert frozen["preview"]["timeline"]==preview["timeline"]
        unchanged=compare(saved,extra).json()
        assert unchanged["rows"]==pair["rows"] and not unchanged["a"]["trial"]["compatible"]
        assert unchanged["a"]["timeline"]==pair["a"]["timeline"]
        newer=temporary("新版",[dict(op="assemble",lines=[1])],p["revision"])
        mismatch=compare(newer,saved).json()
        assert mismatch["alignment"]=="different_base" and not mismatch["rows"]
        assert mismatch["a"]["trial"]["compatible"] and not mismatch["b"]["trial"]["compatible"]
        assert c.post(url,json=dict(revision=rev,ops=plan["ops"])).status_code==409
        assert c.get(url).json()==p
        task = c.post(url+"/export",json=dict(revision=p["revision"],rights_confirmed=True)).json()
        for _ in range(400):
            task = c.get(base+"/api/tasks/"+task["id"]).json()
            if task["stage"]!="rendering":
                break
            time.sleep(.15)
        assert task["stage"]=="ready",task.get("last_error")
        movie=root/task["file_path"]
        check(movie,60,(1920,1080))
        samples=audio(movie)
        for second,channel,hz in [(0,2,770),(1,0,330)]:
            assert color_at(movie,second+.3,100,100)[channel]>220
            assert amplitude(samples,second+.3,hz)>1700
            assert amplitude(samples,second+.3,550)<100
        restored=c.post(url,json=dict(revision=p["revision"],history="undo")).json()
        assert restored["timeline"]==original["timeline"]
        assert c.get(trial).json()["trial"]["compatible"]
        assert c.get(trial).json()["revision"]==restored["revision"]
        assert c.delete(trial).ok and not c.get(trial).ok
        assert compare(saved,extra).status_code==400
        assert c.get(url).json()==restored
        print("Restart, guarded replay, 60-frame 1080p blue/red and 770/330 Hz, undo and isolated removal passed")


if __name__=="__main__":
    with tempfile.TemporaryDirectory() as folder:
        exercise(Path(folder),Path(sys.argv[1]).resolve())

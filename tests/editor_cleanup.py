"""Transactional transcript cleanup, including cuts in the same sentence."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from jsonschema import Draft7Validator

from editor_smoke import server, check, color_at
from editor_story import prepare
from editor_precision import amplitude, audio


def example(root, c, base):
    url, p = prepare(root, c, base)
    ops = [dict(op="edit_line", line=i, text=text) for i, text in enumerate(
        ["清晨嗯海岸呃", "嗯。", "风吹，风吹海面"], 1)]
    ops.append(dict(op="split", clip=1, at=45))
    r = c.post(url, json=dict(revision=p["revision"], ops=ops))
    assert r.ok, r.text
    return url, r.json()


def verify(exe, root, c, base):
    url, original = example(root, c, base)
    rev = original["revision"]

    def post(suffix="", status=200, **values):
        reply = c.post(url+suffix, json={"revision":rev, **values}, timeout=60)
        assert reply.status_code == status, reply.text[:450]
        return reply.json()

    found = post("/cleanup")
    hits = found["matches"]
    assert [(h["text"], h["kind"]) for h in hits] == [
        ("嗯", "filler"), ("呃", "filler"), ("嗯。", "filler"), ("风吹，", "repeat")]
    assert not found["available"]
    assert [(h["start"],h["end"]) for h in hits] == [(None,None),(None,None),(30,60),(None,None)]
    assert found["ops"][0]["cuts"] == [dict(line=2, start=30, end=60, **{"from":0,"to":2})]
    unaligned = post("/cleanup", align=True, lines=[1,3])
    assert not unaligned["ops"] and all(h["note"] for h in unaligned["matches"])
    for invalid in [dict(lines=[0]), dict(lines=[4]), dict(terms=[" "]), dict(terms=["a"]*31),
                    dict(terms=["。"]), dict(repeats=False,fillers=False)]:
        post("/cleanup",400,**invalid)
    post("/cleanup",409,revision=rev-1)
    explicit = post("/cleanup", terms=["风","风吹"], lines=[3])
    assert [(h["from"],h["to"]) for h in explicit["matches"]] == [(0,3),(3,5)]
    # CLI and MCP share the same local analysis and never return raw audio.
    env = dict(os.environ, FRAMEFLOW_URL=base)
    args = [exe.with_name("frameflow"+exe.suffix),"timeline","cleanup",original["id"],str(rev),
            "--line","3","--term","风,风吹"]
    assert json.loads(subprocess.check_output(args,env=env)) == explicit
    def rpc(method, **params):
        request = dict(jsonrpc="2.0", id=1, method=method, params=params)
        reply = subprocess.check_output([exe.with_name("frameflow-mcp"+exe.suffix)], env=env,
            input=(json.dumps(request)+"\n").encode(), timeout=15)
        result = json.loads(reply)["result"]
        assert not result.get("isError"), result
        return result

    schemas = {t["name"]: t["inputSchema"] for t in rpc("tools/list")["tools"]}
    Draft7Validator.check_schema(schemas["edit_timeline"])
    project = dict(id=original["id"], revision=rev)

    def call(name, **fields):
        arguments = {**project, **fields}
        Draft7Validator(schemas[name]).validate(arguments)
        return rpc("tools/call", name=name, arguments=arguments)["structuredContent"]

    # Validate against the advertised schemas before sending any edits, as a
    # strict MCP client would. Both inspection paths identify the same line.
    inspected = call("inspect_cleanup")
    assert inspected == found
    row = call("inspect_phrase", line=2)
    single = {"op":"cut_words", "line":row["line"], "from":0, "to":len(row["text"]),
              "start":row["start"], "end":row["end"]}
    batch_preview = call("edit_timeline", ops=inspected["ops"], dry_run=True)
    assert call("edit_timeline", ops=[single], dry_run=True) == batch_preview
    assert batch_preview["frames"] == 60 and c.get(url).json() == original
    validator = Draft7Validator(schemas["edit_timeline"])
    accent={"op":"highlights","line":1,"words":[{"from":0,"to":2,"start":0,"end":6}]}
    plan=call("edit_timeline",ops=[accent],dry_run=True)
    assert plan["frames"]==original["frames"] and plan["transcript"][0]["words"]==accent["words"]
    assert not validator.is_valid(dict(project,ops=[dict(accent,words=[dict(start=0)])]))
    for invalid in [dict(single, line=0), {"op":"cut_words"}, {"op":"cut_phrases","cuts":[]},
                    {"op":"cut_phrases","cuts":[{"line":1}]}]:
        assert not validator.is_valid(dict(project, ops=[invalid]))
    suggested = post("/suggest", prompt="清理口头禅", playhead=0, clip=1, ripple=True)
    assert suggested["ops"][0]["cuts"] == found["ops"][0]["cuts"]
    assert "跳过 3 处" in suggested["summary"] and suggested["after"]==60
    post("/suggest",400,prompt="批量剪掉「风吹」",playhead=0,clip=1)
    # Two manual word trims, then a whole line crossing a shot boundary,
    # and the earlier of two repetitions. The frame offsets are original.
    cuts = [{**{k:h[k] for k in ("line","from","to")},"start":a,"end":b}
            for h,(a,b) in zip(hits,[(6,9),(24,30),(30,60),(60,66)])]
    def batch(items):
        return [dict(op="cut_phrases", cuts=items, ripple=True)]
    for wrong in [[],[cuts[0],cuts[0]],[cuts[0],dict(cuts[1],start=7)],
                  [cuts[2],dict(cuts[0],to=200)], [dict(cuts[0],line=0)], [cuts[0]]*121]:
        post(status=400, ops=batch(wrong))
    planned = post(ops=batch(cuts[::-1]), dry_run=True)
    assert planned["frames"]==45
    assert planned["transcript"] == [dict(text="清晨海岸",start=0,end=21),
                                      dict(text="风吹海面",start=21,end=45)],planned["transcript"]
    assert c.get(url).json()==original
    edited=call("edit_timeline", ops=batch(cuts))
    assert edited["timeline"] == planned["timeline"]
    post("/cleanup",409)
    srt=c.get(url+"/transcript.srt").content.decode("utf-8-sig")
    assert "00:00:00,700 --> 00:00:01,500\n风吹海面" in srt and "嗯" not in srt
    task=post("/export",revision=rev+1,rights_confirmed=True)
    for _ in range(500):
        task=c.get(base+"/api/tasks/"+task["id"]).json()
        if task["stage"]!="rendering":
            break
        time.sleep(.15)
    assert task["stage"]=="ready", task.get("last_error")
    movie=root/task["file_path"]
    check(movie,45,(1920,1080))
    samples=audio(movie)
    for at,channel,hz in [(.31,0,330),(.56,0,330),(.74,2,770),(1.23,2,770)]:
        assert color_at(movie,at,120,120)[channel]>220
        assert amplitude(samples,at,hz)>1700 and amplitude(samples,at,550)<110
    assert post(revision=rev+1,history="undo")["timeline"]==original["timeline"]
    assert post(revision=rev+2,history="redo")["timeline"]==planned["timeline"]
    print("Cleanup search, CLI, MCP, ordering, conflicts, SRT, undo, redo and full 45-frame decode passed.")


if __name__=="__main__":
    exe=Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as folder:
        root=Path(folder)
        with server(exe,root) as (c,base):
            verify(exe,root,c,base)

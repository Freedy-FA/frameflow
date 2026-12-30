"""Exercise word removal using known colors, tones and a cut across two shots."""
from array import array
from pathlib import Path
from base64 import b64decode
import tempfile
import time
import subprocess
import json
import sys
import os

from editor_smoke import server, check, color_at
from editor_precision import amplitude, audio
from editor_story import prepare


def sentence(root, c, base):
    url, original = prepare(root, c, base)
    ops = [dict(op="import_srt", srt="1\n00:00:00,000 --> 00:00:03,000\n海那个风\n"),
           dict(op="split", clip=1, at=45)]
    r = c.post(url, json=dict(revision=original["revision"], ops=ops))
    assert r.ok, r.text[:300]
    original = r.json()
    assert len(original["transcript"]) == 1
    return url, original


def verify(exe, root, c, base):
    url, p = sentence(root, c, base)
    rev = p["revision"]
    ask = dict(revision=rev, line=1)
    assert c.post(url+"/phrase", json=dict(ask, revision=1)).status_code == 409
    assert c.post(url+"/phrase", json=dict(ask, line=0)).status_code == 400
    r = c.post(url+"/phrase", json=dict(ask, audio=True, align=True))
    assert r.ok, r.text[:300]
    timing = r.json()
    assert not timing["words"] and not timing["available"] and timing["note"]
    assert timing["text"] == "海那个风" and len(timing["levels"]) == 90
    raw = array("h", b64decode(timing["pcm"]))
    assert len(raw) == 90*1600*2
    for i, hz in enumerate((330, 550, 770)):
        assert amplitude(raw[::2], i+.2, hz) > 1700
    args = [exe.with_name("frameflow"+exe.suffix), "timeline", "phrase", p["id"], str(rev), "1"]
    resp = json.loads(subprocess.check_output(args, env=dict(os.environ, FRAMEFLOW_URL=base)))
    assert "pcm" not in resp and resp["levels"] == timing["levels"]
    rpc = dict(jsonrpc="2.0", id=1, method="tools/call",
               params=dict(name="inspect_phrase", arguments=dict(ask, id=p["id"])))
    response = subprocess.check_output([exe.with_name("frameflow-mcp"+exe.suffix)],
        input=(json.dumps(rpc)+"\n").encode(), env=dict(os.environ, FRAMEFLOW_URL=base), timeout=20)
    assert json.loads(response)["result"]["structuredContent"] == resp
    for prompt in ["剪掉第1句里的「那个」", "剪掉第1句里的「没有」"]:
        assert c.post(url+"/suggest", json=dict(revision=rev,prompt=prompt,playhead=0,clip=1)).status_code == 400
    assert c.get(url).json() == p
    cut = {"op":"cut_words", "line":1, "start":30, "end":60, "from":1, "to":3, "ripple":True}
    for invalid in [dict(cut, start=60), dict(cut, to=7), dict(cut, line=0)]:
        assert c.post(url, json=dict(revision=rev, ops=[invalid])).status_code == 400
    body = dict(revision=rev, ops=[cut])
    draft = c.post(url, json=dict(body, dry_run=True)).json()
    assert draft["transcript"] == [dict(start=0, end=60, text="海风")]
    assert c.get(url).json() == p
    saved = c.post(url, json=body).json()
    assert saved["timeline"] == draft["timeline"]
    assert c.post(url, json=body).status_code == 409
    assert c.get(url+"/transcript.srt").content.decode("utf-8-sig").strip().endswith("02,000\n海风")
    task = c.post(url+"/export", json=dict(revision=rev+1, rights_confirmed=True)).json()
    for _ in range(450):
        task = c.get(base+"/api/tasks/"+task["id"]).json()
        if task["stage"] != "rendering":
            break
        time.sleep(.2)
    assert task["stage"] == "ready", task["last_error"]
    movie = root/task["file_path"]
    check(movie, 60, (1920,1080))
    samples = audio(movie)
    for at, channel, freq in [(.4, 0, 330), (.87, 0, 330), (1.04, 2, 770), (1.7, 2, 770)]:
        assert color_at(movie, at, 120, 120)[channel] > 220
        assert amplitude(samples, at, freq) > 1700
        assert amplitude(samples, at, 550) < 100
    assert c.post(url, json=dict(revision=rev+1, history="undo")).json()["timeline"] == p["timeline"]
    print("Phrase inspection, CLI, cross-cut removal, conflicts, SRT and undo passed.")
    print("Full HD 60 frames, red/blue and 330/770 Hz, middle 550 Hz absent.")


if __name__ == "__main__":
    app = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        with server(app, root) as (c, base):
            verify(app, root, c, base)

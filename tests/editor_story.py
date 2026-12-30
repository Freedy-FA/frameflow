"""End-to-end dialogue assembly and saved cuts using isolated generated media."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import time

from editor_precision import amplitude, audio
from editor_smoke import check, color_at, ff, server


def prepare(root, c, base):
    media = root / "三句话.mp4"
    ff("-f", "lavfi", "-i", "color=red:s=320x180:r=30:d=1",
       "-f", "lavfi", "-i", "color=green:s=320x180:r=30:d=1",
       "-f", "lavfi", "-i", "color=blue:s=320x180:r=30:d=1",
       "-f", "lavfi", "-i", "sine=f=330:d=1:r=48000",
       "-f", "lavfi", "-i", "sine=f=550:d=1:r=48000",
       "-f", "lavfi", "-i", "sine=f=770:d=1:r=48000",
       "-filter_complex", "[0:v][3:a][1:v][4:a][2:v][5:a]concat=n=3:v=1:a=1[v][a]",
       "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-c:a", "aac", media)
    with media.open("rb") as f:
        r = c.post(base+"/api/import", data={"rights_confirmed": "true", "title": "三句话"}, files={"file": f})
    assert r.ok, r.text
    projects = base + "/api/studio/timelines"
    project = c.post(projects, json={"kind": "task", "id": r.json()["id"]}).json()
    url = projects + "/" + project["id"]
    srt = ("1\n00:00:00,000 --> 00:00:01,000\n清晨的海岸\n\n"
           "2\n00:00:01,000 --> 00:00:02,000\n午后风吹来\n\n"
           "3\n00:00:02,000 --> 00:00:03,000\n灯塔亮起来\n")
    start = c.post(url, json=dict(revision=1, ops=[dict(op="import_srt", srt=srt)])).json()
    assert start["frames"] == 90
    return url, start


def media_checks(root, c, base, exe):
    url, original = prepare(root, c, base)
    revision = 2

    def post(part="", status=200, **data):
        r = c.post(url+part, json={"revision": revision, **data}, timeout=120)
        assert r.status_code == status, (r.status_code, r.text[:400])
        return r.json()

    def strip(source, rev):
        r = c.post(source + "/filmstrip/1", json=dict(revision=rev), timeout=30)
        assert r.ok and r.headers["content-type"] == "image/jpeg", r.text[:200]
        file = root / "strip.jpg"
        file.write_bytes(r.content)
        pixels = ff("-i", file, "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
        assert len(pixels) == 896 * 64 * 3
        return [max(range(3), key=lambda j: pixels[(32*896+56+i*112)*3+j]) for i in range(8)]

    assert strip(url, 2) == [0, 0, 0, 1, 1, 2, 2, 2]
    post("/filmstrip/0", status=400)
    post("/filmstrip/1", status=409, revision=1)
    long = root / "long.mp4"
    ff("-stream_loop", "10", "-i", root / "三句话.mp4", "-c", "copy", long)
    with long.open("rb") as f:
        r = c.post(base+"/api/import", data={"rights_confirmed":"true", "title":"长视频"}, files={"file": f})
    projects = base + "/api/studio/timelines"
    long_id = c.post(projects, json={"kind": "task", "id": r.json()["id"]}).json()["id"]
    assert len(set(strip(projects + "/" + long_id, 1))) == 3
    print("Short and long source strips contain actual frames")
    preview = post("/suggest", prompt="按第3、1、3句组片", playhead=0, clip=1, ripple=True)
    assert preview["ops"] == [dict(op="assemble", lines=[3,1,3], padding=0, ripple=True)]
    draft = post(dry_run=True, ops=preview["ops"])
    assert [l["text"] for l in draft["transcript"]] == ["灯塔亮起来", "清晨的海岸", "灯塔亮起来"]
    assert c.get(url).json() == original
    save = dict(action="save", name="三句原版")
    post(status=400, version=save, history="undo")
    post(status=400, version=save, ops=preview["ops"])
    p = post(version=save)
    assert p["versions"][0]["current"] and p["undo"] == 1
    revision = p["revision"]
    post(status=409, revision=2, version=save)
    post(status=400, version=save)
    post(status=400, version=dict(action="forget", revision=9))
    p = post(ops=preview["ops"])
    revision = p["revision"]
    assert p["timeline"] == draft["timeline"] and not p["versions"][0]["current"]
    restore = dict(action="restore", revision=2)
    assert post(dry_run=True, version=restore)["timeline"] == original["timeline"]
    assert c.get(url).json() == p
    task = post("/export", rights_confirmed=True)
    for _ in range(500):
        task = c.get(base+"/api/tasks/"+task["id"]).json()
        if task["stage"] != "rendering":
            break
        time.sleep(.2)
    assert task["stage"] == "ready", task["last_error"]
    movie = root / task["file_path"]
    check(movie, 90, (1920,1080))
    samples = audio(movie)
    for sec, channel, freq in [(0, 2, 770), (1, 0, 330), (2, 2, 770)]:
        assert color_at(movie, sec+.3, 100, 100)[channel] > 220
        assert amplitude(samples, sec+.3, freq) > 1700
        assert amplitude(samples, sec+.3, 550) < 100
    print("Reordered 3-1-3 at 1080p. Verified blue/red/blue and 770/330/770 Hz")
    assert post(version=restore)["timeline"] == original["timeline"]
    revision += 1
    assert post(history="undo")["timeline"] == p["timeline"]
    revision += 1
    assert post(version=dict(action="forget", revision=2))["versions"] == []
    revision += 1
    cli = exe.with_name("frameflow"+exe.suffix)
    env = dict(os.environ, FRAMEFLOW_URL=base)
    subprocess.check_call([cli,"timeline","save-version",p["id"],str(revision),"剪辑版本"], env=env, stdout=subprocess.DEVNULL)
    subprocess.check_call([cli,"timeline","restore-version",p["id"],str(revision+1),str(revision),"--dry-run"], env=env, stdout=subprocess.DEVNULL)
    assert c.get(url).json()["revision"] == revision+1
    print("Version conflicts, restoration, undo and CLI passed")


if __name__ == "__main__":
    executable = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        with server(executable, folder) as (session, origin):
            media_checks(folder, session, origin, executable)

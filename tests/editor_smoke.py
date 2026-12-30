"""Exercise the embedded timeline API with generated media, no outside services."""
from array import array
import json
import math
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import requests


def ff(*args):
    return subprocess.check_output(["ffmpeg", "-v", "error", "-nostdin", *args])


def fixtures(root):
    ff("-f", "lavfi", "-i", "color=c=teal:s=480x270:r=30:d=4",
       "-f", "lavfi", "-i", "sine=f=390:duration=4:sample_rate=48000",
       "-vf", "drawbox=x=0:y=0:w=160:h=270:color=red:t=fill",
       "-af", "volume=0:enable='between(t,1,2)'", "-c:v", "libx264", "-c:a", "aac", root / "source.mp4")
    ff("-f", "lavfi", "-i", "color=c=gold:s=200x200", "-frames:v", "1", root / "still.png")
    ff("-f", "lavfi", "-i", "sine=f=710:duration=0.7", root / "beep.wav")


@contextmanager
def server(binary, root, data_dir="./剪辑 测试"):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    child = subprocess.Popen([binary], cwd=root, env=dict(os.environ, FRAMEFLOW_PORT=str(port),
                             VIDEO_WORKBENCH_DATA=data_dir, RUST_LOG="warn"))
    try:
        with requests.Session() as c:
            c.trust_env = False
            for _ in range(100):
                try:
                    if c.get(base + "/api/health", timeout=1).ok:
                        break
                except requests.ConnectionError:
                    time.sleep(.1)
                assert child.poll() is None
            else:
                raise TimeoutError("server")
            assert c.get(base + "/api/studio/timelines").status_code == 403
            c.headers.update({"X-Frameflow": "studio"})
            yield c, base
    finally:
        child.terminate()
        child.wait(20)


def check(path, frames, size, sound=True):
    info = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-count_frames",
                      "-show_streams", "-of", "json", path]))
    video = next(s for s in info["streams"] if s["codec_type"] == "video")
    assert (video["width"], video["height"]) == size
    assert int(video["nb_read_frames"]) == frames, video
    audio = next((s for s in info["streams"] if s["codec_type"] == "audio"), None)
    assert bool(audio) == sound
    if sound:
        assert abs(float(audio["duration"]) - frames / 30) < .04
        assert audio["sample_rate"] == "48000"
    ff("-xerror", "-i", path, "-f", "null", "-")


def color_at(path, pos, x, y):
    raw = ff("-ss", str(pos), "-i", path, "-vf", f"crop=4:4:{x}:{y},scale=1:1,format=rgb24",
             "-frames:v", "1", "-f", "rawvideo", "-")
    assert len(raw) == 3
    return tuple(raw)


def check_mix(path):
    """Check the actual sound. Timing metadata cannot catch a silent mix."""
    hz = 8000
    samples = array("h", ff("-i", path, "-map", "0:a:0", "-ar", str(hz),
                            "-ac", "1", "-f", "s16le", "-"))
    if sys.byteorder != "little":
        samples.byteswap()

    def tone(start, frequency):
        a = int(start * hz)
        block = samples[a:a+hz//10]
        assert len(block) == hz//10
        phase = 2 * math.pi * frequency / hz
        cos = sum(v * math.cos(phase*i) for i, v in enumerate(block))
        sin = sum(v * math.sin(phase*i) for i, v in enumerate(block))
        return 2 * math.hypot(cos, sin) / len(block)

    # Main audio only, repeated overlay inside a pause, 2x speech with
    # pitch preserved alongside the overlay, then silence under the still.
    assert tone(.5, 390) > 1000 and tone(.5, 710) < 80
    assert tone(1.8, 710) > 250 and tone(1.8, 390) < 80
    assert tone(2.2, 390) > 1000 and tone(2.2, 710) > 250
    assert max(map(abs, samples[int(3.2*hz):int(3.4*hz)])) < 80


def model_test(c, base, url, task_id):
    received = []

    class Stub(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            received.append(body)
            operations = [
                {"op": "set", "clip": 1, "caption": "本地模拟建议"},
                {"op": "set", "clip": 1, "media": {"task": task_id}},
                {"op": "set", "clip": 1, "speed": 0},
                {"op": "publish"},
                {"op": "assemble", "lines": [2,1], "ripple": False},
                {"op": "assemble", "lines": [2,1], "ripple": False},
                {"op": "trim", "clip": 1, "left": 5, "right": 3},
            ]
            data = {"summary": "核对建议", "ops": [operations[len(received)-1]]}
            reply = json.dumps({"choices": [{"message": {"content": json.dumps(data)}}]}).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(reply)))
            self.end_headers()
            self.wfile.write(reply)

    with ThreadingHTTPServer(("127.0.0.1", 0), Stub) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            c.post(base + "/api/studio/settings", json={
                "base_url": f"http://127.0.0.1:{server.server_port}/v1", "text": "test-editor",
                "vision": "test-vision", "api_key": "mock-only",
            }).raise_for_status()
            args = dict(revision=1, clip=1, playhead=0, model=True, prompt="加字幕")
            assert c.post(url + "/suggest", json=args).status_code == 400 and not received
            args["consent"] = True
            valid = c.post(url + "/suggest", json=args)
            assert valid.json()["ops"][0]["caption"] == "本地模拟建议", valid.text
            for _ in range(3):
                assert c.post(url + "/suggest", json=args).status_code == 400
            assert len(received) == 4
            timed = "1\n00:00:00,000 --> 00:00:01,000\n逐句甲\n\n2\n00:00:02,000 --> 00:00:03,000\n逐句乙\n"
            args.update(prior=[dict(op="import_srt", srt=timed)], ripple=True)
            assert c.post(url+"/suggest", json=args).status_code == 400
            assert "逐句甲" not in json.dumps(received[-1],ensure_ascii=False)
            args.update(dialogue=True)
            ordered = c.post(url+"/suggest", json=args).json()
            assert "逐句甲" in json.dumps(received[-1],ensure_ascii=False)
            assert ordered["ops"][-1] == dict(op="assemble", lines=[2,1], padding=0, ripple=True)
            assert ordered["after"] == 60
            trimmed = c.post(url+"/suggest", json=args).json()
            assert trimmed["ops"][-1] == dict(op="excise", ripple=True,
                                              ranges=[dict(start=0,end=5),dict(start=117,end=120)])
            assert trimmed["after"] == 112
            for body in received:
                assert body["model"] == "test-editor"
                raw = json.dumps(body, ensure_ascii=False)
                assert all(x not in raw for x in [task_id, "source.mp4", "测试剪辑", "mock-only", "base64"])
            assert c.get(url).json()["revision"] == 1
        finally:
            server.shutdown()


def clients(exe, base, project, folder):
    cli = exe.with_name("frameflow" + exe.suffix)
    mcp = exe.with_name("frameflow-mcp" + exe.suffix)
    if not (cli.exists() and mcp.exists()):
        print("CLI/MCP binaries absent, build --bins to include client checks")
        return
    env = dict(os.environ, FRAMEFLOW_URL=base)

    def cmd(*args):
        return json.loads(subprocess.check_output([cli, "timeline", *args], env=env))

    p = cmd("show", project)
    revision = str(p["revision"])
    proposal = cmd("suggest", project, revision, "音量50")
    ops = folder / "ops.json"
    ops.write_text(json.dumps(dict(proposal, project_id="wrong-project")), encoding="utf-8")
    invalid = subprocess.run([cli, "timeline", "apply", project, revision, str(ops)],
                             env=env, capture_output=True, timeout=10)
    assert invalid.returncode and b"another project" in invalid.stderr
    ops.write_text(json.dumps(proposal), encoding="utf-8")
    assert cmd("apply", project, revision, str(ops), "--dry-run")["dry_run"]
    p = cmd("apply", project, revision, str(ops))
    assert p["timeline"]["clips"][0]["volume"] == 50
    args = {"id": project, "revision": p["revision"], "history": "undo"}
    payloads = [("tools/list", {}), ("tools/call", {"name": "edit_timeline", "arguments": args}),
                ("tools/call", {"name": "export_timeline", "arguments": args})]
    lines = "".join(json.dumps(dict(jsonrpc="2.0", id=i, method=op, params=data))+"\n"
                    for i, (op, data) in enumerate(payloads))
    replies = [json.loads(s)["result"] for s in subprocess.check_output(
        [mcp], input=lines.encode(), env=env, timeout=15).splitlines()]
    assert "suggest_edit" in [it["name"] for it in replies[0]["tools"]]
    assert replies[1]["structuredContent"]["timeline"]["clips"][0]["volume"] == 100
    assert replies[2]["isError"]
    print("editor CLI and MCP passed")


def run(c, base, root):
    api = base + "/api/"
    timelines = api + "studio/timelines"

    def request(url, code=200, **kwargs):
        r = c.post(url, timeout=100, **kwargs)
        assert r.status_code == code, (url, r.status_code, r.text[:900])
        return r

    def upload(route, name):
        with open(root / name, "rb") as f:
            fields = {"rights_confirmed": "true"} if route != "studio/music" else {}
            if route == "import":
                fields["title"] = "测试剪辑"
            return request(api + route, data=fields,
                           files={"file": f}).json()

    def post(url, **kwargs):
        return request(url, json=kwargs).json()

    task = upload("import", "source.mp4")
    img = {"material": upload("materials", "still.png")["id"]}
    music = {"music": upload("studio/music", "beep.wav")["id"]}
    p = post(timelines, kind="task", id=task["id"])
    url = timelines + "/" + p["id"]
    assert p["frames"] == 120 and p["revision"] == 1
    model_test(c, base, url, task["id"])
    wave = post(url + "/waveform/1", revision=1)
    assert len(wave) == 600 and max(wave[170:275]) < 12 and min(wave[40:130]) > 35
    assert c.get(url, headers={"Origin": "https://example.org"}).status_code == 403
    assert post(url + "/suggest", revision=1, clip=1, playhead=0, prompt="去静音")["after"] < 112
    # Audition a pan. The red stripe must move out of shot while the saved
    # landscape project and its history stay untouched.
    move = post(url + "/suggest", revision=1, clip=1, playhead=0, prompt="方形；向右平移；2倍速")
    assert move["project_id"] == p["id"] and move["after"] == 60
    small = root / "preview.mp4"
    small.write_bytes(request(url + "/preview", json=dict(revision=1, ops=move["ops"])).content)
    check(small, 60, (360, 360))
    assert color_at(small, 0, 120, 100)[0] > 200 and color_at(small, 1.95, 120, 100)[0] < 30
    assert c.get(url).json() == p
    # Text-based editing is a dry run until explicitly accepted. Delete
    # exactly the quiet second; dialogue before/after it must stay audible.
    dialogue = post(timelines, kind="task", id=task["id"])
    edit_url = timelines + "/" + dialogue["id"]
    script = ("1\n00:00:00,067 --> 00:00:00,567\nMorning\n\n"
              "2\n00:00:01,000 --> 00:00:02,000\nPause\n\n"
              "3\n00:00:02,500 --> 00:00:03,000\nNight\n")
    ops = [dict(op="split", clip=1, at=45), dict(op="import_srt", srt=script)]
    draft = post(edit_url, revision=1, ops=ops, dry_run=True)
    assert len(draft["transcript"]) == 3 and c.get(edit_url).json() == dialogue
    assert c.get(edit_url+"/transcript.srt").content == b""
    request(edit_url, 400, json=dict(revision=1, ops=[dict(op="import_srt", srt="invalid")]))
    saved = post(edit_url, revision=1, ops=ops)
    assert saved["transcript"] == draft["transcript"]
    assert c.get(edit_url+"/transcript.srt").content.decode().strip() == script.strip()
    plan = post(edit_url+"/suggest", revision=2, clip=1, playhead=0, prompt="剪掉第2句；第2句改为 Evening")
    assert plan["ops"][0] == dict(op="cut_range", start=30, end=60)
    assert plan["after"] == 90 and plan["count"] == 2
    small.write_bytes(request(edit_url+"/preview", json=dict(revision=2, ops=plan["ops"])).content)
    check(small, 90, (640, 360))
    assert c.get(edit_url).json() == saved
    speech = array("h", ff("-i", small, "-ac", "1", "-ar", "8000", "-f", "s16le", "-"))
    if sys.byteorder != "little":
        speech.byteswap()
    for start in (4000, 9500, 14000, 21000):
        assert max(map(abs, speech[start:start+500])) > 1000
    updated = post(edit_url, revision=2, ops=plan["ops"])
    assert updated["transcript"][1] == {"start": 45, "end": 60, "text": "Evening"}
    assert updated["timeline"]["clips"][1]["in_frame"] == 60
    assert post(edit_url, revision=3, history="undo")["timeline"] == saved["timeline"]
    assert post(edit_url, revision=4, history="redo")["timeline"] == updated["timeline"]
    request(edit_url, 409, json=dict(revision=2, ops=plan["ops"]))
    # Inspect the subtitle band on both sides of the two phrases.
    def verify_subtitles(path):
        pixels = ff("-i", path, "-vf", "scale=640:360,crop=220:80:230:245,format=gray", "-f", "rawvideo", "-")
        bright = [max(pixels[i:i+17600]) > 195 for i in range(0, len(pixels), 17600)]
        assert len(bright) == 90
        assert [i for i, on in enumerate(bright) if on] == [*range(2, 17), *range(45, 60)], bright
    verify_subtitles(small)
    dialogue_job = post(edit_url+"/export", revision=5, rights_confirmed=True)
    for _ in range(300):
        rendered = c.get(api+"tasks/"+dialogue_job["id"]).json()
        if rendered["stage"] != "rendering":
            break
        time.sleep(.2)
    assert rendered["stage"] == "ready", rendered["last_error"]
    verify_subtitles(root / rendered["file_path"])
    assert post(timelines, kind="task", id=rendered["id"])["transcript"] == updated["transcript"]
    print("dialogue preview and export: frames, sound, history and snapshot passed", flush=True)
    request(url + "/preview", 409, json=dict(revision=2, ops=move["ops"]))
    request(url + "/preview", 400, json=dict(revision=1, ops=[dict(op="set", clip=1, motion=dict(x=50, y=10, zoom=999))]))
    suggestion = post(url + "/suggest", revision=1, clip=1, playhead=60, prompt="分割；第2段2倍速")
    assert suggestion["after"] == 90
    assert post(url, revision=1, ops=suggestion["ops"], dry_run=True)["frames"] == 90
    assert c.get(url).json()["revision"] == 1
    request(url + "/suggest", 400, json=dict(revision=1, clip=1, playhead=0, model=True, prompt="横屏"))
    request(url, 400, json=dict(revision=1, ops=[{"op": "split", "clip": 1, "at": 60},
                                               {"op": "set", "clip": 1, "in_frame": 119}]))
    assert c.get(url).json()["frames"] == 120
    p = post(url, revision=1, ops=suggestion["ops"])
    request(url, 409, json=dict(revision=1, history="undo"))
    assert post(url, revision=2, history="undo")["frames"] == 120
    assert post(url, revision=3, history="redo")["frames"] == 90
    p = post(url, revision=4, ops=[
        dict(op="canvas", aspect="square"),
        dict(op="set", clip=1, caption="你好 {\\pos(0,0)}", volume=90, zoom=110, x=0, fade_in=3),
        dict(op="set", clip=2, look="mono", transition="dissolve", fade_out=6),
        dict(op="insert", at=3, item=dict(media=img, frames=15, transition="slide", motion=dict(zoom=135, x=45, y=50))),
        dict(op="layer", item=dict(start=10, frames=30, content=dict(kind="text", text="标题", size=92, x=50, y=20))),
        dict(op="layer", item=dict(start=15, frames=30, content=dict(kind="overlay", media=img, width=25, x=100, y=0))),
        dict(op="layer", item=dict(start=30, frames=60, content=dict(kind="sound", media=music,
                                    fade=5, volume=25, repeat=True))),
    ])
    assert p["frames"] == 105 and p["revision"] == 5
    assert "00:00:00,333 --> 00:00:01,333" in c.get(url + "/srt").content.decode()
    assert "｛＼pos" in c.get(url + "/srt").content.decode()
    small.write_bytes(request(url + "/preview", json={"revision": 5}).content)
    check(small, 105, (360, 360))
    check_mix(small)
    request(url + "/export", 400, json={"revision": 5, "rights_confirmed": False})
    export = post(url + "/export", revision=5, rights_confirmed=True)
    assert export["edit"]["revision"] == 5
    post(url, revision=5, history="undo")
    task_url = api + "tasks/" + export["id"]
    for _ in range(300):
        export = c.get(task_url).json()
        if export["stage"] != "rendering":
            break
        time.sleep(.2)
    assert export["stage"] == "ready", export["last_error"]
    dest = root / export["file_path"]
    check(dest, 105, (1080, 1080))
    check_mix(dest)
    # The overlay is visible at 1s but absent at 0.3s and after its end.
    def pixel(pos):
        return color_at(dest, pos, 1000, 50)
    assert pixel(.3)[0] < 60 and pixel(1)[0] > 190 and pixel(1.8)[0] < 60
    # Dissolve starts with the last teal frame and ends with a gray picture.
    assert pixel(2)[1] - pixel(2)[0] > 50 and max(pixel(2.6)) - min(pixel(2.6)) < 10
    assert c.get(api + "tasks/" + task["id"]).json()["updated_at"] == task["updated_at"]
    manifest = post(task_url + "/publish", rights_confirmed=True, platforms=["douyin"],
                    expected_updated_at=export["updated_at"])["publish_manifest"]
    assert manifest["edit"] == export["edit"]
    assert post(timelines, kind="task", id=export["id"])["timeline"] == p["timeline"]
    copy = post(timelines, kind="import", timeline=p["timeline"])
    assert copy["id"] != p["id"] and copy["timeline"] == p["timeline"]
    silent = post(timelines, kind="storyboard", aspect="vertical", subtitles=True, plan=dict(
        title="测试分镜", scenes=[dict(seconds=.5, visual="画面", keyword="", line="字幕", material_id=img["material"])]))
    assert silent["timeline"]["clips"][0]["caption"] == "字幕"
    small.write_bytes(request(timelines + "/" + silent["id"] + "/preview", json={"revision": 1}).content)
    check(small, 15, (360, 640), False)
    short = post(timelines, kind="import", timeline=dict(title="短帧", aspect="landscape", clips=[
        dict(media=img, frames=1), dict(media=img, speed=200, frames=3, transition="wipe"),
        dict(media={"task": task["id"]}, in_frame=100, speed=50, frames=40, volume=0),
    ]))
    small.write_bytes(request(timelines + "/" + short["id"] + "/preview", json={"revision": 1}).content)
    check(small, 44, (640, 360), False)
    job = post(url + "/export", revision=6, rights_confirmed=True)
    assert post(api + "studio/edits/" + job["id"])["cancelled"]
    for _ in range(80):
        cancelled = c.get(api + "tasks/" + job["id"]).json()
        if cancelled["stage"] == "failed":
            break
        time.sleep(.1)
    assert "已取消" in cancelled["last_error"] and not cancelled["file_path"]
    renders = root / "剪辑 测试" / "renders"
    for _ in range(30):
        if not list(renders.iterdir()):
            break
        time.sleep(.1)
    assert not list(renders.iterdir())
    return p["id"]


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as folder:
        target = Path(folder)
        fixtures(target)
        with server(exe, target) as (session, origin):
            project = run(session, origin, target)
        with server(exe, target) as (session, origin):
            reopened = session.get(origin + "/api/studio/timelines/" + project).json()
            assert reopened["revision"] == 6 and reopened["redo"] == 1
            clients(exe, origin, project, target)
        print("editor smoke passed")

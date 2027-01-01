"""Offline studio integration test. Uses only ephemeral loopback services and synthetic media."""
import base64
import json
import os
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import socket
import subprocess
import sys
import tempfile
import threading
import time

import requests


def ffmpeg(*args):
    return subprocess.check_output(["ffmpeg", "-v", "error", "-nostdin", *args])


calls = []
prompts = []
heard = []
rules = dict(name="极简观察", summary="先让颜色占满屏幕", structure="由近及远",
             visuals="极简留白", rhythm="每次停留三秒", narration="保留空拍", music="轻柔渐入", look="soft")
report = dict(summary="色块", visuals="纯色", rhythm="等时", narration="口播",
              differences="颜色", question="希望保留怎样的节奏？", rules=rules)
plan = dict(title="测试成片", description="合成样片", tags=["测试"], scenes=[
    dict(visual="sky", keyword="sky", seconds=1.2, line="清晨"),
    dict(visual="sea", keyword="sea", seconds=1.3, line="海浪"),
])


class Stub(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def reply(self, data):
        body = data if isinstance(data, bytes) else json.dumps(data).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def handle_request(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        data = json.loads(raw) if raw.startswith(b"{") else {}
        calls.append(self.path)
        assert self.path.startswith("/v1/"), "only model requests are allowed"
        assert self.headers["authorization"] == "Bearer model-test"
        if self.path == "/v1/chat/completions":
            if data["model"] != "listening":
                assert data["reasoning_effort"] == "xhigh"
            content = data["messages"][1]["content"]
            if isinstance(content, str):
                prompt = json.loads(content)
                if "分组风格分析" in prompt:
                    assert len(prompt["分组风格分析"]) > 1
                    assert "recaps" not in content
                    result = report
                else:
                    prompts.append(prompt)
                    assert "模拟转录" not in content and "样片复述" not in content
                    times = prompt["逐镜时长"]
                    result = dict(plan, scenes=[plan["scenes"][i % 2] for i in range(len(times))]) if times else plan
            elif data["model"] == "listening":
                assert len(content) == 2 and content[1]["type"] == "input_audio"
                assert content[1]["input_audio"]["format"] == "mp3"
                track = base64.b64decode(content[1]["input_audio"]["data"])
                pcm = subprocess.check_output(["ffmpeg","-v","error","-i","pipe:0","-ac","1","-ar","8000",
                                               "-f","s16le","pipe:1"], input=track)
                heard.append(len(pcm)/16000)
                result = {"observation":"听到持续单音，无法确认背景音乐。"}
            elif content[0]["text"] == "识别主色":
                result = {"color": "红"}
            else:
                infos = [json.loads(p["text"]) for p in content if p["type"] == "text" and p["text"].startswith("{")]
                assert 1 <= len(infos) <= 6
                assert 2*len(infos) <= sum(p["type"] == "image_url" for p in content) <= 6*len(infos)
                for info in infos:
                    if info["有音轨"]:
                        assert info["混音测量"]["peak_dbfs"] > -40
                result = dict(report, recaps=[
                    dict(index=i["片号"], retelling="样片复述，绿色画面持续到结尾。",
                         sound="模拟转录" if i["口播转写_前180秒最多2400字"] else "未转录",
                         moments=[dict(sample=1, caption="开场色块"), dict(sample=3, caption="绿色延续", seconds=999)])
                    for i in infos])
            self.reply({"choices": [{"message": {"content": json.dumps(result)}}]})
        elif self.path == "/v1/audio/transcriptions":
            assert b"reference.mp3" in raw
            self.reply({"text": "模拟转录"})
        elif self.path == "/v1/audio/speech":
            self.reply(audio)
        elif self.path == "/v1/images/generations":
            self.reply({"data": [{"b64_json": base64.b64encode(png).decode()}]})
        elif self.path == "/v1/videos":
            self.reply({"status": "completed", "id": "test_1"})
        elif self.path == "/v1/videos/test_1/content":
            self.reply(video.read_bytes())
        else:
            self.send_error(404)

    do_GET = do_POST = handle_request


def agent_clients(url, ref_id, exe, tmp):
    cli = exe.with_name("frameflow" + exe.suffix)
    mcp = exe.with_name("frameflow-mcp" + exe.suffix)
    if not cli.is_file() or not mcp.is_file():
        print("SKIP: run cargo build --bins for CLI and MCP checks")
        return
    env = dict(os.environ, FRAMEFLOW_URL=url)

    def command(*args, allowed=True):
        r = subprocess.run([str(cli), *args], capture_output=True, timeout=30, env=env)
        if not allowed:
            assert r.returncode and b"model_consent" in r.stderr
            return
        assert not r.returncode, r.stderr.decode()
        return json.loads(r.stdout)

    before = len(calls)
    command("study", ref_id, allowed=False)
    choices = command("skills")
    assert {s["rules"]["name"] for s in choices} == {"悬念科普", "节拍快剪", "生活纪实", "火柴人白板讲解"}
    assert len(calls) == before
    study = command("study", ref_id, "--model-consent")
    file = Path(tmp)/"reviewed.json"
    file.write_text(json.dumps(study, ensure_ascii=False), encoding="utf-8")
    item = command("save-skill", str(file), ref_id, "--level", "timing")
    assert item["rules"] == rules and "recaps" not in item
    storyboard = command("plan-with-skill", item["id"], "天光", "--model-consent")
    assert storyboard["scenes"][0]["seconds"] == 3
    registry = command("accounts")
    assert len(registry["accounts"]) == 2 and not registry["browser_available"]
    account = registry["accounts"][0]["id"]
    revision = command("get", ref_id)["updated_at"]
    dispatch_args = ["dispatch", ref_id, "--account", account, "--mode", "assist",
                     "--expected-updated-at", revision, "--rights-confirmed"]
    denied = subprocess.run([str(cli), *dispatch_args], env=env, capture_output=True, timeout=10)
    assert denied.returncode and b"confirm_publish" in denied.stderr
    assert command("get", ref_id)["updated_at"] == revision
    bad_copy = subprocess.run([str(cli), *dispatch_args, "--confirm-publish", "--copies",
        json.dumps({account:{"account_id":account}})], env=env, capture_output=True, timeout=10)
    assert bad_copy.returncode and b"only title" in bad_copy.stderr
    assert command("get", ref_id)["updated_at"] == revision
    sent = command(*dispatch_args, "--confirm-publish", "--copies",
        json.dumps({account:{"title":"账号标题","description":"简介","tags":["清晨"]}}))
    assert sent["stage"] == "distributing"
    assert sent["deliveries"][0]["title"]=="账号标题" and sent["title"]!="账号标题"
    assert sent["deliveries"][0]["tags"]==["清晨"]
    for _ in range(40):
        current = command("get", ref_id)
        if current["stage"] != "distributing":
            break
        time.sleep(.12)
    assert current["deliveries"][0]["status"] == "failed"
    delivery_log=command("deliveries","--account",account)
    assert all("analysis" not in entry and "file_path" not in entry for entry in delivery_log)
    assert [entry["deliveries"] for entry in delivery_log if entry["id"]==ref_id]==[current["deliveries"]]
    assert all(d["account_id"]==account for entry in delivery_log for d in entry["deliveries"])
    assert command("receipts", ref_id) == current
    publication = dict(id=ref_id, accounts=[account], copies={account:{"title":"MCP 标题","tags":[]}}, mode="draft", rights_confirmed=True,
                       creative_statement="ai_generated", expected_updated_at=current["updated_at"])
    requests = [
        ("list_video_skills", {}),
        ("study_videos", dict(references=[ref_id], model_consent=False)),
        ("study_videos", dict(references=[ref_id], model_consent=True)),
        ("save_video_skill", dict(references=[ref_id],rules=dict(rules,name="MCP 测试"))),
        ("plan_with_skill", dict(id=item["id"],topic="花开",model_consent=True)),
        ("list_publish_accounts", {}),
        ("refresh_receipts", dict(id=ref_id)),
        ("dispatch_video", dict(publication, confirm_publish=False)),
        ("dispatch_video", dict(publication, confirm_publish=True)),
        ("list_deliveries", dict(account_id=account)),
        ("cancel_delivery", dict(id=ref_id,job_id=current["deliveries"][0]["job_id"])),
    ]
    messages = [json.dumps(dict(jsonrpc="2.0", id=i, method="tools/call",
                                params=dict(name=name, arguments=args))) for i,(name,args) in enumerate(requests)]
    data = subprocess.check_output([str(mcp)], input=("\n".join(messages)+"\n").encode(),
                                   timeout=50, env=env)
    rows = [json.loads(line)["result"] for line in data.splitlines()]
    assert [r["isError"] for r in rows] == [False, True, False, False, False, False, False, True, False,False,True], rows
    assert rows[5]["structuredContent"] == registry
    assert rows[6]["structuredContent"] == current
    assert rows[8]["structuredContent"]["deliveries"][-1]["mode"] == "draft"
    assert rows[8]["structuredContent"]["deliveries"][-1]["title"] == "MCP 标题"
    assert any(entry["id"]==ref_id and entry["deliveries"][-1]["tags"]==[] for entry in rows[9]["structuredContent"])
    print("PASS: CLI and MCP reach the same distribution registry, require consent and return independent receipts")
    assert rows[0]["structuredContent"][0]["id"] == item["id"]
    assert rows[2]["structuredContent"]["rules"] == rules
    assert rows[3]["structuredContent"]["rules"]["name"] == "MCP 测试"
    assert rows[4]["structuredContent"]["scenes"][0]["seconds"] == 3
    assert prompts[-1]["新主题"] == "花开"
    print("PASS: CLI and MCP study, consent, save, list, plan with saved timing")


def run(url):
    client = requests.Session()
    client.trust_env = False
    headers = {"X-Frameflow": "studio"}
    base = url + "/api/"
    studio = base + "studio/"
    for _ in range(80):
        try:
            if client.get(base + "health", timeout=1).ok:
                break
        except requests.ConnectionError:
            time.sleep(.1)
    assert client.get(studio + "settings").status_code == 403
    assert client.get(studio + "skills").status_code == 403
    assert client.get(studio + "studies").status_code == 403
    client.headers.update(headers)
    assert client.get(studio + "settings", headers={"Origin": "https://example.org"}).status_code == 403

    def submit(path, body=None, status=200, **kwargs):
        response = client.post(studio + path, json=body, timeout=30, **kwargs)
        assert response.status_code == status, response.text[:220]
        return response.json()

    def wait(task):
        for _ in range(300):
            t = client.get(base + "tasks/" + task["id"], timeout=3).json()
            if t["stage"] not in ("rendering", "distributing", "analyzing"):
                assert t["stage"] != "failed", t["last_error"]
                return t
            time.sleep(.12)
        raise TimeoutError("task")

    local = "http://127.0.0.1:" + str(mock.server_port)
    cfg = dict(base_url=local+"/v1", vision="test", text="test", image="image",
               asr="asr", listening="listening", speech="voice", voice="example", video="video", reasoning_effort="xhigh",
               api_key="model-test")
    public = submit("settings", cfg)
    assert public["has_api_key"] and "api_key" not in public and all("matrix" not in k for k in public)
    assert submit("test", public)["ok"]
    accounts = client.get(studio+"accounts").json()
    assert not accounts["accounts"] and len(accounts["platforms"]) == 8
    assert not accounts["browser_available"]  # disable all real platform access in this test
    saved = [submit("accounts", dict(platform=p, label="本机测试")) for p in ["douyin", "kuaishou"]]
    assert client.get(studio+"accounts").json()["accounts"] == saved
    submit("accounts", dict(platform="douyin", label="本机测试"), status=400)
    task = client.post(base+"import", files={"file": ("ref.mp4", video.read_bytes())},
                       data={"rights_confirmed": "true"}).json()
    ref = wait(client.post(base+"tasks/"+task["id"]+"/analyze", json={}).json())
    assert ref["analysis"]["audio"]["pulse_bpm"] is None
    ids = [ref["id"]]
    submit("style", dict(references=ids, consent=False, transcribe=True), status=400)
    submit("style", dict(references=ids*2, consent=True, transcribe=True), status=400)
    style = submit("style", dict(references=ids, consent=True, transcribe=True))
    assert style["rules"] == rules and all(p.startswith("/v1/") for p in calls)
    assert style["recaps"][0]["sound"] == "模拟转录"
    assert style["recaps"][0]["transcribed"] is True
    assert not heard and "listening" not in style["recaps"][0]
    assert [m["seconds"] for m in style["recaps"][0]["moments"]] == [.45, 2.5]
    brief = dict(references=ids, topic="大海", notes="", report=style, level="story", aspect="vertical")
    script = submit("plan", brief)
    assert prompts[-1]["创作方向"]["视频 Skill"] == rules
    for scene, kind in zip(script["scenes"], ["image", "video"]):
        item = submit("generate", dict(prompt=scene["visual"], kind=kind,
                                       aspect="vertical", seconds=scene["seconds"]))
        scene["material_id"] = item["id"]
    music = submit("music", files={"file": ("test.mp3", audio)})["id"]
    production = dict(**brief, plan=script, voice=True, subtitles=True, music=music)
    targets = [dict(account_id=a["id"], platform=a["platform"], label=a["label"]) for a in saved]
    request = dict(production=production, confirm_publish=False, rights_confirmed=True, targets=targets)
    submit("produce", request, status=400)
    assert not any(t.get("deliveries") for t in client.get(base+"tasks").json())
    request["confirm_publish"] = True
    child = wait(submit("produce", request))
    assert child["stage"] == "ready"
    assert [d["status"] for d in child["deliveries"]] == ["failed", "failed"]
    assert all("浏览器" in d["message"] and d["mode"]=="assist" for d in child["deliveries"])
    assert len({d["job_id"] for d in child["deliveries"]}) == 2
    updated = submit(child["id"]+"/receipts", {})
    assert updated == child
    for invalid in [targets*2, [dict(targets[0], label="错误")]]:
        submit(child["id"]+"/dispatch", dict(expected_updated_at=updated["updated_at"],
               confirm_publish=True, rights_confirmed=True, targets=invalid), status=400)
    submit(child["id"]+"/dispatch", dict(expected_updated_at=updated["updated_at"],
           confirm_publish=True, rights_confirmed=True, targets=targets, creative_statement="none"), status=400)
    assert all(p.startswith("/v1/") for p in calls)
    stream = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_streams",
                                                "-of", "json", child["file_path"]]))["streams"]
    assert {s["codec_type"] for s in stream} == {"video", "audio"}
    assert next(s for s in stream if s["codec_type"] == "video")["nb_frames"] == "75"
    ffmpeg("-i", child["file_path"], "-f", "null", "-")
    assert "recaps" not in child["production"]["report"]
    # Rebuild editable shots, without synthesizing or distributing a second time.
    prior_calls = list(calls)
    timeline = submit("timelines", dict(kind="task", id=child["id"]))
    clips = timeline["timeline"]["clips"]
    assert [c["mix"]["in_frame"] for c in clips] == [0, 36]
    assert all(c["mix"]["task"] == child["id"] and c["caption"] for c in clips)
    path = "timelines/" + timeline["id"]
    submit(path, dict(revision=1, ops=[dict(op="split", clip=1, at=15), dict(op="move", clip=3, to=1)]))
    duplicate = wait(submit(path + "/export", dict(revision=2, rights_confirmed=True)))
    assert not duplicate.get("deliveries") and calls == prior_calls
    info = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_streams",
                                               "-of", "json", duplicate["file_path"]]))["streams"]
    assert next(s for s in info if s["codec_type"] == "video")["nb_frames"] == "75"
    assert any(s["codec_type"] == "audio" for s in info)
    print("PASS: editable studio clips, mixed voice, independent timeline export")
    print("PASS: synthetic references, ASR, vision, script, images, video, TTS, music, 75 frames, two destinations, receipts, duplicate guard")

    # Cross a batch boundary, exercising the no-audio path and grouping logic.
    silent = ffmpeg("-i", str(video), "-an", "-c:v", "copy", "-f", "mp4",
                    "-movflags", "frag_keyframe+empty_moov", "-")
    group = ids[:]
    for n in range(6):
        task = client.post(base+"import", files={"file": (f"{n}.mp4", silent)},
                           data={"rights_confirmed": "true"}).json()
        row = wait(client.post(base+"tasks/"+task["id"]+"/analyze", json={}).json())
        assert not row["analysis"]["has_audio"] and "audio" not in row["analysis"]
        group.append(row["id"])
    count = calls.count("/v1/chat/completions")
    result = submit("style", dict(references=group, consent=True, transcribe=False))
    assert calls.count("/v1/chat/completions") == count + 3
    assert calls.count("/v1/audio/transcriptions") == 1
    assert [r["index"] for r in result["recaps"]] == list(range(1, 8))
    assert result["recaps"][0]["sound"] == "未转录"
    assert not any(row["transcribed"] for row in result["recaps"])
    before = len(calls)
    assert client.get(studio+"studies").json() == []
    submit("studies", dict(references=ids, report=result), status=400)
    bad_recap = dict(style["recaps"][0], moments=[dict(sample=2, caption="不存在", seconds=999)])
    submit("studies", dict(references=ids, report=dict(style, recaps=[bad_recap])), status=400)
    card = submit("studies", dict(references=group, report=result, ignored="private"))
    assert len(card["titles"]) == 7 and "recaps" not in card
    assert client.get(studio+"studies").json() == [card]
    study_url = studio+"studies/"+card["id"]
    record = client.get(study_url).json()
    assert record["report"] == result and record["references"] == group
    assert all(x not in json.dumps(record) for x in ["model-test", "private", "file_path", "base_url"])
    assert client.delete(study_url).ok and client.get(studio+"studies").json() == []
    assert not client.get(study_url).ok and len(calls) == before
    print("PASS: opt-in review archive, validation, restore and deletion independent of Skills")
    # Exercise the advertised maximum batch size with genuine, independent task IDs.
    full = group[:]
    for n in range(17):
        task = client.post(base+"import", files={"file": (f"full{n}.mp4", silent)},
                           data={"rights_confirmed": "true"}).json()
        full.append(wait(client.post(base+"tasks/"+task["id"]+"/analyze", json={}).json())["id"])
    count = calls.count("/v1/chat/completions")
    maximum = submit("style", dict(references=full, consent=True, transcribe=False))
    assert [row["index"] for row in maximum["recaps"]] == list(range(1, 25))
    assert calls.count("/v1/chat/completions") == count + 5
    submit("style", dict(references=full+ids, consent=True, transcribe=False), status=400)
    assert calls.count("/v1/chat/completions") == count + 5 and not heard
    print("PASS: 24 videos in 4 groups plus 1 synthesis, 25th rejected without model call")
    assert not heard
    short = submit("style", dict(references=group[:2], consent=True, transcribe=False, listen=True))
    assert "持续单音" in short["recaps"][0]["listening"]
    assert len(heard) == 1 and 3 <= heard[0] < 3.2 and "listening" not in short["recaps"][1]
    long = Path(video).parent/"long.mp4"
    ffmpeg("-stream_loop", "-1", "-i", str(video), "-t", "36", "-c", "copy", str(long))
    extra = client.post(base+"import", files={"file": ("long.mp4", long.read_bytes())},
                        data={"rights_confirmed": "true"}).json()
    wait(client.post(base+"tasks/"+extra["id"]+"/analyze", json={}).json())
    submit("style", dict(references=[extra["id"]], consent=True, transcribe=False, listen=True))
    assert len(heard) == 2 and 23.8 < heard[-1] < 24.2, heard
    print("PASS: opt-in audio model receives bounded samples, silent references skipped")
    builtins = client.get(studio+"skills").json()
    assert len(builtins) == 4
    manual = dict(rules=rules, level="timing", aspect="landscape")
    for invalid in ([], [0.249], [31], [1]*31, [30]*7):
        submit("skills", dict(manual, timing=invalid), status=400)
    item = submit("skills", dict(manual, timing=[1, .25, 2]))
    assert item["source_count"] == 0 and item["timing"] == [1, .25, 2]
    item_url = studio+"skills/"+item["id"]
    edited = client.put(item_url, json=dict(manual, timing=[3, 1], revision=1)).json()
    assert edited["timing"] == [3, 1] and edited["revision"] == 2
    assert client.delete(item_url, json=dict(revision=2)).ok
    entry = submit("skills", dict(references=group, rules=rules, aspect="square", level="timing"))
    assert entry["timing"] == [3] and entry["source_count"] == 7
    assert "recaps" not in entry and "references" not in entry
    skill_url = studio+"skills/"+entry["id"]
    edit = dict(revision=1, rules=dict(rules, name="灰度特写", look="mono"), level="timing", aspect="square")
    assert client.put(studio+"skills/"+builtins[0]["id"], json=edit).status_code == 400
    assert client.put(skill_url, json=edit).json()["revision"] == 2
    assert client.put(skill_url, json=edit).status_code == 400
    md = client.get(skill_url+"/markdown").content.decode()
    assert md.startswith("---\nname: frameflow-") and "灰度特写" in md and "轻柔渐入" in md
    assert all(x not in md for x in ["样片复述", "模拟转录", "model-test", ref["id"]])
    saved = dict(level="timing", aspect="square", topic="旅行", skill=dict(id=entry["id"],revision=1))
    submit("plan", saved, status=400)
    saved["skill"]["revision"] = 2
    submit("plan", dict(saved, references=ids), status=400)
    Path(ref["file_path"]).unlink()  # The synthetic video is no longer available.
    one = submit("plan", saved)
    assert prompts[-1]["创作方向"]["视频 Skill"] == edit["rules"]
    assert [s["seconds"] for s in one["scenes"]] == [3]
    one["scenes"][0]["material_id"] = script["scenes"][0]["material_id"]
    render = dict(production=dict(**saved, plan=one, voice=False, subtitles=False, notes=""),
                  confirm_publish=False, rights_confirmed=True, targets=[])
    one["scenes"][0]["seconds"] = 2
    submit("produce", render, status=400)
    one["scenes"][0]["seconds"] = 3
    output = wait(submit("produce", render))
    assert output["stage"] == "ready" and output["production"]["report"]["rules"] == edit["rules"]
    assert not output["production"]["references"] and output["production"]["skill"] == saved["skill"]
    pix = ffmpeg("-i", output["file_path"], "-frames:v", "1", "-vf", "crop=32:32",
                 "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
    assert len(pix) == 32*32*3 and all(max(rgb)-min(rgb) <= 2 for rgb in zip(pix[::3], pix[1::3], pix[2::3]))
    assert client.delete(skill_url, json={"revision":1}).status_code == 400
    assert client.delete(skill_url, json={"revision":2}).ok
    assert client.get(studio+"skills").json() == builtins
    submit("plan", saved, status=400)
    assert all(p.startswith("/v1/") for p in calls)
    print("PASS: 7 video recaps, audio statistics, SKILL.md, version guards, independent Skill render and grayscale pixels")
    agent_clients(url, group[-1], executable, tmp)


if __name__ == "__main__":
    executable = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        video = Path(tmp)/"ref.mp4"
        ffmpeg("-f", "lavfi", "-i", "color=c=green:s=256x256:r=30:d=3", "-f", "lavfi",
               "-i", "sine=frequency=550:duration=3", "-c:v", "libx264", "-c:a", "aac", str(video))
        png = ffmpeg("-f", "lavfi", "-i", "color=skyblue:s=160x160", "-frames:v", "1",
                     "-c:v", "png", "-f", "image2pipe", "-")
        audio = ffmpeg("-f", "lavfi", "-i", "sine=frequency=440:duration=0.6", "-f", "mp3", "-")
        mock = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
        threading.Thread(target=mock.serve_forever, daemon=True).start()
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        app = subprocess.Popen([str(executable)], cwd=tmp, env=dict(os.environ, FRAMEFLOW_PORT=str(port),
                               FRAMEFLOW_DATA=tmp, FRAMEFLOW_PUBLISH_BROWSER=str(Path(tmp)/"no-browser")), stdout=subprocess.DEVNULL)
        try:
            run("http://127.0.0.1:"+str(port))
        finally:
            app.terminate()
            app.wait(timeout=8)
            mock.shutdown()
            mock.server_close()

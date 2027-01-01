"""Operate a real editor from one MCP session and a separate CLI, offline."""
import base64
from concurrent.futures import ThreadPoolExecutor
import filecmp
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from uuid import uuid4

from jsonschema import Draft7Validator
from editor_groups import srt
from editor_precision import amplitude, audio
from editor_smoke import check, color_at, ff, fixtures, server


def check_audio(root, command, cli, call, project):
    """Use the import results as-is, then listen for both tones in a trial mix."""
    pid, rev = project["id"], project["revision"]
    library = Path(command("health")["data_dir_absolute"])
    assert library.samefile(root / "剪辑 测试")
    saved = library / "timelines" / (pid + ".json")
    before = saved.read_bytes()
    music_dir = library / "music"
    narration = root / "我的 旁白.wav"
    narration.write_bytes((root / "beep.wav").read_bytes())
    args = dict(file=narration.name, rights_confirmed=True)
    command("import-audio", narration.name, error="invalid_arguments")
    command("import-audio", narration.name, "--rights-confirmed", "--duck", error="invalid_arguments")
    command("import-audio", "missing.wav", "--rights-confirmed", error="io_error")
    command("import-audio", "still.png", "--rights-confirmed", error="invalid_request")
    call("import_audio", file=narration.name, error="invalid_arguments")
    for bad in [dict(rights_confirmed=False), dict(rights_confirmed="true"), dict(kind="other"),
                dict(duck=True), dict(start=53999, frames=2), dict(frames=0), dict(volume=201),
                dict(start=-1), dict(start=1.5), dict(frame=10), dict(file=" ")]:
        call("import_audio", **dict(args, **bad), error="invalid_arguments")
    assert not list(music_dir.glob("*"))

    voice = call("import_audio", **args, start=30, frames=120)
    bed = root / "短 配乐.wav"
    ff("-f", "lavfi", "-i", "sine=f=550:duration=0.411:sample_rate=48000", bed)
    music = command("import-audio", bed.name, "--kind", "music", "--rights-confirmed",
                    "--duck", "--frames", project["frames"])
    assert voice["kind"] == "narration" and music["kind"] == "music"
    assert voice["id"] != music["id"] and len(list(music_dir.glob("*"))) == 2
    for result, start, length, is_voice in [(voice, 30, voice["frames"], True), (music, 0, 120, False)]:
        assert result["media"] == {"music": result["id"]} and result["fps"] == 30
        actual = float(subprocess.check_output(["ffprobe", "-v", "error", "-select_streams", "a:0",
                       "-show_entries", "stream=duration", "-of", "csv=p=0", music_dir / (result["id"] + ".m4a")]))
        assert abs(result["duration_seconds"] - actual) < 1e-6 and result["frames"] == int(actual * 30 + .5)
        op, = result["ops"]
        item = op["item"]
        assert op["op"] == "layer" and (item["start"], item["frames"]) == (start, length)
        sound = item["content"]
        assert sound["kind"] == "sound" and sound["media"] == result["media"]
        assert sound["voice"] is is_voice and sound["repeat"] is (not is_voice)
        assert sound["duck"] is (not is_voice) and sound["volume"] == (100 if is_voice else 35)
        assert "path" not in result and narration.name not in str(result) and bed.name not in str(result)

    dry = cli("apply", pid, rev, "-", "--dry-run", "--summary", data=json.dumps(music).encode())
    assert dry["dry_run"] and dry["layer_count"] == 1 and dry["revision"] == rev
    draft = call("edit_timeline", id=pid, revision=rev, ops=voice["ops"], dry_run=True, summary=True)
    layers = call("get_timeline", id=pid, revision=rev, proposal_id=draft["proposal_id"], view="layers")
    assert layers["items"][0]["item"]["content"]["media"] == voice["media"]
    ops = [dict(op="set", clip=1, volume=0)] + voice["ops"] + music["ops"]
    preview = root / "混音试剪.mp4"
    cli("preview", pid, rev, "--proposal", "-", "--output", preview, data=json.dumps(ops).encode())
    samples = audio(preview)
    # Narration starts at 1s and ends at 1.7s. The short bed loops through the end.
    levels = [amplitude(samples, at, 550) for at in (.2, 1.4, 3.6)]
    assert levels[1] < .65 * min(levels[0], levels[2]) and min(levels[0], levels[2]) > 400, levels
    assert amplitude(samples, 1.4) > 1200 and max(amplitude(samples, at) for at in (.2, 3.6)) < 100

    # Check both upload routes with the same small, compressible long file.
    long_file = root / "long.flac"
    ff("-f", "lavfi", "-i", "anullsrc=r=16000:cl=mono:d=182", long_file)
    capped = call("import_audio", file=long_file.name, kind="music", rights_confirmed=True)
    assert 5400 <= capped["frames"] <= 5402 and "180" in capped["warning"]
    full = command("import-audio", long_file.name, "--rights-confirmed", "--frames", 30, "--volume", 80)
    assert full["frames"] >= 5460 and full["kind"] == "narration" and "warning" not in full
    item = full["ops"][0]["item"]
    assert item["frames"] == 30 and item["content"]["volume"] == 80
    assert cli("show", pid) == project and saved.read_bytes() == before
    print("PASS: audio imports, duration, dry runs, narration and looping ducked music", levels)


def check_preview_conflicts(root, http, base, cli, call, pid):
    """Change the cut in another window after the encoder has started."""
    scratch = root / "剪辑 测试" / "renders"
    dest = root / "过期预览.mp4"
    with ThreadPoolExecutor(1) as worker:
        for mode in ("preview", "proposal", "mix"):
            before = cli("show", pid)
            revision = before["revision"]
            existing = set(scratch.glob("preview-*"))
            if mode == "mix":
                job = worker.submit(http.post, base + f"/api/studio/timelines/{pid}/mix",
                                    json=dict(revision=revision), timeout=45)
            else:
                args = ["--proposal", "-"] if mode == "proposal" else []
                ops = b'[{"op":"set","clip":1,"volume":37}]' if args else None
                job = worker.submit(cli, "preview", pid, revision, "--output", dest, *args,
                                    data=ops, error="conflict")
            deadline = time.monotonic() + 15
            while not set(scratch.glob("preview-*")) - existing:
                assert not job.done() and time.monotonic() < deadline, mode
                time.sleep(.005)
            changed = call("edit_timeline", id=pid, revision=revision,
                           ops=[dict(op="set", clip=1, volume=40 + revision)])
            result = job.result()
            assert (result.status_code if mode == "mix" else result["http_status"]) == 409
            assert not dest.exists() and cli("show", pid) == changed
            deadline = time.monotonic() + 8
            while set(scratch.glob("preview-*")) - existing:
                assert time.monotonic() < deadline, mode
                time.sleep(.05)
    print("PASS: concurrent edits invalidate current, proposed and audio-only previews")


def exercise(exe, root, http, base):
    env = dict(os.environ, FRAMEFLOW_URL=base)

    def command(*args, data=None, error=None):
        run = subprocess.run([exe, "--json-errors", *map(str, args)],
                             cwd=root, env=env, input=data, capture_output=True, timeout=45)
        if error:
            assert run.returncode and not run.stdout, run
            details = json.loads(run.stderr)
            assert details["code"] == error, details
            return details
        assert run.returncode == 0, run.stderr
        return json.loads(run.stdout)

    def cli(*args, **kwargs):
        return command("timeline", *args, **kwargs)

    mcp = exe.with_name("frameflow-mcp" + exe.suffix)
    proc = subprocess.Popen([mcp], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env, cwd=root)

    def rpc(method, **params):
        request = dict(jsonrpc="2.0", id=1, method=method, params=params)
        proc.stdin.write((json.dumps(request) + "\n").encode())
        proc.stdin.flush()
        response = proc.stdout.readline()
        assert response, (method, proc.poll())
        return json.loads(response)["result"]

    def call(tool, *, error=None, image=None, **args):
        if not error:
            Draft7Validator(schemas[tool]).validate(args)
        result = rpc("tools/call", name=tool, arguments=args)
        data = result["structuredContent"]
        assert result["isError"] == bool(error), str(data)[:400]
        if error:
            assert data["code"] == error, data
        assert json.loads(result["content"][0]["text"]) == data
        if image:
            picture = result["content"][1]
            assert picture["type"] == "image" and picture["mimeType"] == "image/jpeg"
            assert "jpeg_base64" not in data
            # The per-frame coordinates should remain much smaller than image data.
            assert len(result["content"][0]["text"]) < 500 + 300 * len(data["sample_frames"])
            assert [v["frame"] for v in data["frame_context"]] == data["sample_frames"]
            image.write_bytes(base64.b64decode(picture["data"], validate=True))
        return data

    try:
        rpc("initialize", protocolVersion="2025-06-18")
        proc.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
        schemas = {t["name"]: t["inputSchema"] for t in rpc("tools/list")["tools"]}
        audio_schema = Draft7Validator(schemas["import_audio"])
        assert not audio_schema.is_valid(dict(file="sample.wav", rights_confirmed=False))
        assert not audio_schema.is_valid(dict(file="sample.wav", rights_confirmed=True, duck=True))
        # Use a valid MP4 with a large free box to exercise multiple upload chunks.
        source = root / "source.mp4"
        with source.open("ab") as stream:
            stream.write((2**21).to_bytes(4, "big") + b"free" + bytes(2**21 - 8))
        task = call("import_video", file=source.name, rights_confirmed=True,
                    title="导入后核对", tags=["第一段", "第二段"])
        assert filecmp.cmp(source, root / task["file_path"], shallow=False)
        assert task["title"] == "导入后核对" and task["tags"] == ["第一段", "第二段"]
        p = call("create_timeline", task=task["id"], original=True)
        check_audio(root, command, cli, call, p)
        pid = p["id"]
        key = dict(id=pid, revision=1)
        # JSON strings and negative numbers must not select the default clip or playhead.
        for bad in [dict(clip="2"), dict(clip=-1), dict(playhead=0.5), dict(playhead=None),
                    dict(playhead=-1), dict(prompt=42), dict(ripple="true"), dict(compact=[])]:
            args = dict(key, prompt="音量50")
            args.update(bad)
            call("suggest_edit", **args, error="invalid_arguments")

        captions = root / "我的 台词.srt"
        script = srt([(n, n + 1, ("灯塔 & C++" if n in (2, 70) else "海边") + f"第{n+1}帧。")
                      for n in range(120)])
        captions.write_text(script, encoding="utf-8-sig")
        for file in ["source.mp4", "missing.srt"]:
            call("edit_timeline", **key, srt_file=file,
                 error="io_error" if file.endswith("srt") else "invalid_arguments")
        (root / "large.srt").write_bytes(b"x" * 512001)
        call("edit_timeline", **key, srt_file="large.srt", error="invalid_arguments")
        draft = call("edit_timeline", **key, srt_file=captions.name, dry_run=True, summary=True)
        assert draft["dry_run"] and draft["line_count"] == 120 and draft["revision"] == 1
        assert cli("show", pid) == p
        # A file modified after review must not silently replace the reviewed text.
        captions.write_text("changed", encoding="utf-8")
        pending = call("get_timeline", **key, proposal_id=draft["proposal_id"], query="灯塔")
        assert pending["dry_run"] and [r["line"] for r in pending["items"]] == [3, 71]
        assert call("get_timeline", **key, query="灯塔")["items"] == []
        # Keep pending SRT text local while refining it. The saved timeline is still empty.
        moved_draft = call("suggest_edit", **key, prior=draft["proposal_id"], summary=True,
                           prompt="把提到“第71帧”的那句放到开头")
        assert moved_draft["operation_types"] == ["import_srt", "move_line"]
        assert moved_draft["round_count"] == 0 and not {"ops", "rounds", "transcript"} & moved_draft.keys()
        assert len(json.dumps(moved_draft)) < 1000
        front = call("get_timeline", **key, proposal_id=moved_draft["proposal_id"], query="第71帧")
        assert front["items"][0]["line"] == 1 and front["dry_run"]
        assert cli("show", pid) == p
        committed = call("edit_timeline", **key, proposal_id=draft["proposal_id"], summary=True)
        assert committed["revision"] == 2 and not committed["dry_run"] and "timeline" not in committed
        key.update(revision=2)
        assert call("get_timeline", **key, view="summary") == cli("show", pid, "--view", "summary") == committed
        full = call("get_timeline", **key)
        page = call("get_timeline", **key, query="灯塔 & c++", limit=1)
        assert page["total"] == 2 and page["next_offset"] == 1 and page["items"][0]["line"] == 3
        follow = cli("show", pid, "--revision", 2, "--query", "灯塔 & c++", "--offset", 1)
        assert follow["items"] == [dict(full["transcript"][70], line=71)]
        assert follow["next_offset"] is None and "timeline" not in follow
        assert len(json.dumps(full)) > 20 * len(json.dumps(page))
        assert call("get_timeline", id=pid, offset=120)["items"] == []
        assert call("get_timeline", **key, view="layers")["total"] == 0
        call("get_timeline", **key, limit=0, error="invalid_arguments")
        call("get_timeline", **key, view="clips", query="x", error="invalid_request")
        call("get_timeline", **key, view="summary", offset=1, error="invalid_request")
        call("get_timeline", id=pid, revision=1, offset=1, error="conflict")
        cli("show", "--query", "灯塔", error="invalid_arguments")

        # Inspect post-edit numbering before deciding on a second round.
        move = call("suggest_edit", **key, prompt="把提到“第71帧”的那句放到开头")
        moved = dict(key, proposal_id=move["proposal_id"])
        query = dict(query="灯塔", limit=1)
        head = call("get_timeline", **moved, **query)
        assert head["dry_run"] and head["revision"] == 2 and head["next_offset"] == 1
        assert head["items"] == [dict(full["transcript"][70], line=1, start=0, end=1)]
        assert call("get_timeline", **moved, **query, offset=1)["items"][0]["line"] == 4
        assert call("get_timeline", **key, proposal=move, **query) == head
        assert cli("show", pid, "--proposal", "-", "--revision", 2, "--query", "灯塔", "--limit", 1,
                   data=json.dumps(move).encode()) == head
        assert call("get_timeline", **moved) == call("edit_timeline", **moved, dry_run=True, summary=True)
        full_draft = call("get_timeline", **moved, view="full")
        assert full_draft == call("edit_timeline", **moved, dry_run=True)
        assert len(json.dumps(full_draft)) > 20 * len(json.dumps(head))
        assert call("get_timeline", **key, **query) == page
        assert cli("show", pid) == full
        cli("show", pid, "--proposal", "-", error="invalid_arguments")
        for bad in [dict(id=pid, proposal=move), dict(moved, proposal=move),
                    dict(moved, id=str(uuid4())), dict(moved, revision=3)]:
            call("get_timeline", **bad, error="invalid_arguments")
        schema = Draft7Validator(schemas["get_timeline"])
        assert not schema.is_valid(dict(id=pid, proposal=move))
        assert not schema.is_valid(dict(moved, proposal=move))
        inspect = base + f"/api/studio/timelines/{pid}/inspect"
        assert http.post(inspect, json={"ops": move["ops"]}, timeout=5).status_code == 400
        assert http.post(inspect, params={"revision": 2}, json={"ops": move["ops"], "dry_run": False},
                         timeout=5).status_code == 422
        assert http.post(inspect, params=dict(revision=2, **query), json={"ops": move["ops"]},
                         timeout=5).json() == head
        assert cli("show", pid) == full

        # The introductory CLI example should be verifiable without reading
        # every caption and every asset in the project.
        zoom = cli("suggest", pid, 2, "第1段在2秒分割；第2段推近到130%")
        shots = call("get_timeline", **key, proposal=zoom, view="clips", offset=1)
        assert shots["total"] == 2 and len(shots["items"]) == 1
        shot = shots["items"][0]
        assert shot["clip"] == 2 and shot["zoom"] == 100 and shot["motion"]["zoom"] == 130
        assert "cues" not in shot and "caption" not in shot
        words = [{"start": 70, "end": 71, "from": 0, "to": 2}]
        accents = call("edit_timeline", **key, dry_run=True, summary=True,
                       ops=[dict(op="highlights", line=71, words=words)])
        marked = call("get_timeline", **key, proposal_id=accents["proposal_id"], query="第71帧")
        assert marked["items"][0]["words"] == words

        # Discover and use a local cutaway without falling back to HTTP or the web editor.
        still = root / "海边 灯塔.png"
        still.write_bytes((root / "still.png").read_bytes())
        command("import-material", still.name, error="invalid_arguments")
        call("import_material", file=still.name, rights_confirmed=False, error="invalid_arguments")
        assert command("materials") == call("list_materials") == dict(total=0, offset=0, next_offset=None, items=[])
        photo = call("import_material", file=still.name, credit="自绘 C++ & frame", rights_confirmed=True)
        movie = command("import-material", "source.mp4", "--rights-confirmed")
        assert photo["name"] == still.name and photo["duration_seconds"] is None and "signature" not in photo
        assert movie["duration_seconds"] > 3.9 and "signature" not in movie
        library = call("list_materials", limit=1)
        assert library["total"] == 2 and library["next_offset"] == 1
        second = command("materials", "--offset", 1)
        assert second["next_offset"] is None
        assert {row["id"] for row in library["items"] + second["items"]} == {photo["id"], movie["id"]}
        match = command("materials", "--query", "灯塔")
        assert match == call("list_materials", query="c++ & Frame")
        assert match["total"] == 1 and "signature" not in match["items"][0]
        material = match["items"][0]["id"]
        overlay = call("suggest_edit", **key, prompt="按台词配画面",
                       broll=dict(sources=[dict(material=material)], lines=[3]))
        assert overlay["ops"] == cli("suggest", pid, 2, "按台词配画面", "--material", material, "--line", 3)["ops"]
        assert overlay["ops"][0]["item"]["content"]["media"] == {"material": photo["id"]}
        assert call("edit_timeline", **key, proposal_id=overlay["proposal_id"],
                    dry_run=True, summary=True)["layer_count"] == 1
        layers = call("get_timeline", **key, proposal_id=overlay["proposal_id"], view="layers")
        assert layers["dry_run"] and layers["items"][0]["item"]["content"]["media"]["material"] == material
        photo_test = root / "cutaway.jpg"
        call("preview_timeline", **key, proposal=overlay, sample_frames=[2], image=photo_test)
        cutaway = ff("-i", photo_test, "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
        pixel = (45 * 640 + 320) * 3
        assert cutaway[pixel] > 200 and cutaway[pixel+1] > 150 and cutaway[pixel+2] < 50

        first = call("suggest_edit", **key, prompt="第1段在2秒分割")
        refined = call("suggest_edit", **key, prompt="第2段镜像", prior=first["proposal_id"])
        assert len(refined["rounds"]) == 2
        ref = dict(key, proposal_id=refined["proposal_id"])
        for bad in [dict(ops=[]), dict(history="undo"), dict(srt_file=captions.name), dict(proposal=first),
                    dict(revision=1), dict(id=str(uuid4())), dict(proposal_id=str(uuid4()))]:
            call("edit_timeline", **dict(ref, **bad), error="invalid_arguments")
        saved = call("save_edit_trial", **ref, name="第二段镜像")
        reopened = call("read_edit_trials", id=pid, trial=saved["id"])
        assert reopened["ops"] == refined["ops"] and reopened["rounds"] == refined["rounds"]
        # A saved trial can be reviewed without loading its dialogue or prompts
        # into the agent context. The CLI has no session-local proposal cache.
        metadata = cli("trials", pid, saved["id"], "--summary")
        assert metadata["trial"] == saved and metadata["line_count"] == 120
        assert metadata["operation_types"] == [op["op"] for op in refined["ops"]]
        assert not {"preview", "rounds", "ops", "proposal_id"} & metadata.keys()
        assert len(json.dumps(metadata)) * 20 < len(json.dumps(reopened))
        dry = call("edit_timeline", **ref, dry_run=True, summary=True)
        assert dry["clip_count"] == 2 and dry["dry_run"] and dry["revision"] == 2
        proposed = call("get_timeline", **ref, view="clips", offset=1)
        assert proposed["dry_run"] and proposed["items"][0]["mirror"]
        raw = call("edit_timeline", **key, ops=refined["ops"], dry_run=True, summary=True)
        assert call("edit_timeline", **key, proposal_id=raw["proposal_id"], dry_run=True, summary=True) == dry
        call("save_edit_trial", **key, proposal_id=raw["proposal_id"], name="no history", error="invalid_arguments")

        data = json.dumps(refined, ensure_ascii=False).encode("utf-8-sig")
        assert cli("apply", pid, 2, "-", "--dry-run", "--summary", data=data) == dry
        assert cli("suggest", pid, 2, "第2段镜像", "--prior", "-",
                   data=json.dumps(first).encode())["ops"] == refined["ops"]
        for bad in [dict(revision=1), dict(project_id=str(uuid4())), dict(ops=None)]:
            call("edit_timeline", **key, proposal=dict(refined, **bad), error="invalid_arguments")
            cli("preview", pid, 2, "--proposal", "-", "--output", "bad.mp4",
                data=json.dumps(dict(refined, **bad)).encode(), error="invalid_arguments")
        assert not (root / "bad.mp4").exists()
        preview = root / "试剪 预览.mp4"
        info = cli("preview", pid, 2, "--proposal", "-", "--output", preview.name, data=data)
        assert Path(info["output_path"]).samefile(preview) and info["bytes"] == preview.stat().st_size
        check(preview, 120, (640, 360))
        cli("preview", pid, 2, "--output", preview, error="invalid_arguments")
        assert color_at(preview, .5, 45, 45)[0] > 200 and color_at(preview, 3, 45, 45)[0] < 40
        image = root / "sheet.jpg"
        sheet = call("preview_timeline", **ref, sample_frames=[59, 60], image=image)
        assert sheet["columns"] == 2 and sheet["sample_frames"] == [59, 60] and sheet["frames"] == 120
        cut_jpeg = root / "试剪剪口.jpeg"
        cli_sheet = cli("preview", pid, 2, "--proposal", "-", "--sample-frames", "59,60",
                        "--output", cut_jpeg, data=data)
        assert Path(cli_sheet.pop("output_path")).samefile(cut_jpeg)
        assert cli_sheet.pop("bytes") == cut_jpeg.stat().st_size and cli_sheet == sheet
        assert cut_jpeg.read_bytes() == image.read_bytes()
        cli("preview", pid, 2, "--sample-frames", "0", "--output", cut_jpeg, error="invalid_arguments")
        assert cut_jpeg.read_bytes() == image.read_bytes()
        cli("preview", pid, 2, "--sample-frames", "0", "--output", "bad.mp4", error="invalid_arguments")
        assert not (root / "bad.mp4").exists()
        # The stripe is red on the left until frame 59, then on the right.
        samples_pixels = ff("-i", image, "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
        assert len(samples_pixels) == 1280 * 360 * 3
        red = [samples_pixels[(45 * 1280 + x) * 3] for x in [45, 685, 1240]]
        assert red[0] > 200 and red[1] < 40 and red[2] > 200, red
        for frames in [[120], [9, 2], [1, 1], list(range(7))]:
            call("preview_timeline", **ref, sample_frames=frames, error="invalid_request")
            cli("preview", pid, 2, "--sample-frames", ",".join(map(str, frames)), "--output", "bad.jpg",
                error="invalid_request")
            assert not (root / "bad.jpg").exists()
        assert cli("show", pid) == full and len(call("list_tasks")["items"]) == 1

        # Simulate handing the job to a different session. Even the short reply
        # must retain the reviewed operations and their original prompt boundaries.
        rpc("initialize", protocolVersion="2025-06-18")
        call("edit_timeline", **ref, error="invalid_arguments")
        resume = call("read_edit_trials", id=pid, trial=saved["id"], summary=True)
        ref = dict(key, proposal_id=resume.pop("proposal_id"))
        assert resume == metadata
        assert call("get_timeline", **ref, view="clips", offset=1) == proposed
        extra = call("suggest_edit", **key, prior=ref["proposal_id"], prompt="金色字幕")
        assert extra["rounds"][:-1] == refined["rounds"]
        done = call("edit_timeline", **ref, summary=True)
        assert done["revision"] == 3 and done["clip_count"] == 2
        unavailable = call("read_edit_trials", id=pid, trial=saved["id"], summary=True)
        assert unavailable["revision"] == 3 and not unavailable["trial"]["compatible"]
        assert not {"proposal_id", "operation_types", "ops", "rounds", "preview"} & unavailable.keys()
        assert cli("trials", pid, saved["id"], "--summary") == unavailable
        call("edit_timeline", **ref, error="conflict")
        call("preview_timeline", **ref, error="conflict")
        call("get_timeline", **ref, query="灯塔", error="conflict")
        cli("show", pid, "--revision", 2, "--proposal", "-", data=data, error="conflict")
        cli("preview", pid, 2, "--output", "stale.mp4", error="conflict")
        assert not (root / "stale.mp4").exists()
        clip = cli("show", pid, "--view", "clips", "--offset", 1)["items"][0]
        assert (clip["clip"], clip["start"], clip["end"]) == (2, 60, 120)
        assert clip["mirror"]
        assert proposed["items"] == [clip]
        assert cli("show", pid)["timeline"] == reopened["preview"]["timeline"]
        # Eviction and a new handshake invalidate references, never fall back to fresh edits.
        for _ in range(8):
            last = call("suggest_edit", id=pid, revision=3, prompt="音量50")
        call("edit_timeline", **ref, error="invalid_arguments")
        rpc("initialize", protocolVersion="2025-06-18")
        call("edit_timeline", id=pid, revision=3, proposal_id=last["proposal_id"], error="invalid_arguments")
        portable = call("edit_timeline", id=pid, revision=3, proposal=last, dry_run=True, summary=True)
        assert portable["revision"] == 3 and portable["dry_run"] and portable["proposal_id"]
        checked = dict(id=pid, revision=3, proposal_id=portable["proposal_id"])
        saved = call("save_edit_trial", **checked, name="跨会话预检")
        reopened = call("read_edit_trials", id=pid, trial=saved["id"])
        assert reopened["ops"] == last["ops"] and reopened["rounds"] == last["rounds"]
        continued = call("suggest_edit", id=pid, revision=3, prior=checked["proposal_id"], prompt="金色字幕")
        assert continued["rounds"][:-1] == last["rounds"]
        short = call("suggest_edit", id=pid, revision=3, prior=checked["proposal_id"], prompt="金色字幕",
                     summary=True)
        assert short["round_count"] == 2 and short["operation_types"] == [op["op"] for op in continued["ops"]]
        trial = call("save_edit_trial", id=pid, revision=3, proposal_id=short["proposal_id"], name="精简建议")
        assert call("read_edit_trials", id=pid, trial=trial["id"])["rounds"] == continued["rounds"]
        call("edit_timeline", id=pid, revision=3, proposal=dict(last, rounds=[]), dry_run=True,
             error="invalid_arguments")
        samples = call("preview_timeline", id=pid, revision=3, image=image)
        assert samples["sample_frames"] == [0, 60, 119]
        assert cli("show", pid, "--view", "summary") == done
        named = call("edit_timeline", id=pid, revision=3, version=dict(action="save", name="片头"))
        # HTTP has a separate forget action. MCP only advertises save/restore.
        for version in [dict(action="forget", revision=3), dict(action="save", name="另一版", dry_run=True)]:
            call("edit_timeline", id=pid, revision=4, version=version, error="invalid_arguments")
        assert cli("show", pid) == named
        assert call("edit_timeline", id=pid, revision=4, version=dict(action="restore", revision=3),
                    dry_run=True, summary=True)["dry_run"]
        # Saving a named version advances the revision without changing the
        # cut. A resumed trial must bind to today's revision, not its saved one.
        current = call("read_edit_trials", id=pid, trial=trial["id"], summary=True)
        assert current["trial"]["compatible"] and current["trial"]["revision"] == 3
        assert current["revision"] == named["revision"] == 4
        resume = dict(id=pid, proposal_id=current["proposal_id"])
        call("edit_timeline", **resume, revision=3, error="invalid_arguments")
        applied = call("edit_timeline", **resume, revision=4, summary=True)
        restored = call("edit_timeline", id=pid, revision=applied["revision"], history="undo", summary=True)
        after_undo = call("read_edit_trials", id=pid, trial=trial["id"], summary=True)
        assert after_undo["revision"] == restored["revision"] == 6
        assert after_undo["trial"]["compatible"] and after_undo["proposal_id"] != current["proposal_id"]
        call("edit_timeline", **resume, revision=4, error="conflict")
        assert cli("show", pid)["timeline"] == named["timeline"]

        # Inspect and play a checkpoint while a shorter, vertical cut is live.
        # The second shot and original subtitle only exist in the older cut.
        changes = [dict(op="remove", clip=2), dict(op="canvas", aspect="vertical"),
                   dict(op="edit_line", line=3, text="已更新的字幕")]
        call("edit_timeline", id=pid, revision=6, ops=changes, summary=True)
        cli("save-version", pid, 7, "短版")
        current = cli("show", pid)
        assert current["revision"] == 8 and current["frames"] == 60
        versions = call("get_timeline", id=pid, view="versions", limit=1)
        assert versions["items"] == current["versions"][:1] and versions["items"][0]["current"]
        assert versions["total"] == 2 and versions["next_offset"] == 1
        older = cli("show", pid, "--view", "versions", "--revision", 8, "--offset", 1)
        assert older["items"] == current["versions"][1:] and not older["items"][0]["current"]
        assert "timeline" not in older and "transcript" not in older
        saved = dict(id=pid, revision=8, saved_revision=older["items"][0]["revision"])
        summary = call("get_timeline", **saved)
        assert summary == cli("show", pid, "--revision", 8, "--saved-revision", 3)
        assert summary["dry_run"] and summary["saved_revision"] == 3 and summary["revision"] == 8
        assert summary["frames"] == 120 and summary["aspect"] == "landscape"
        assert summary["vs_current"] == dict(changed_fields=["aspect", "clips"], frame_delta=60,
                                              first_clip=1, first_layer=None, first_line=3)
        same = call("get_timeline", id=pid, revision=8, saved_revision=7)["vs_current"]
        assert same == dict(changed_fields=[], frame_delta=0, first_clip=None, first_layer=None, first_line=None)
        assert "pending_reviews" not in summary and "timeline" not in summary
        original = call("get_timeline", **saved, view="full")
        assert original["timeline"] == named["timeline"] and "review_pins" not in original
        assert call("get_timeline", **saved, view="clips", offset=1)["items"] == [clip]
        assert call("get_timeline", **saved, query="灯塔", limit=1)["items"][0]["line"] == 3
        assert not call("get_timeline", id=pid, revision=8, query="灯塔")["items"]
        old_sheet = call("preview_timeline", **saved, sample_frames=[59, 60], image=image)
        assert old_sheet["saved_revision"] == 3 and old_sheet["revision"] == 8
        assert [(v["clip"], v["at"]) for v in old_sheet["frame_context"]] == [(1, 59), (2, 0)]
        saved_jpeg = root / "旧版剪口.jpg"
        old_cli = cli("preview", pid, 8, "--saved-revision", 3, "--sample-frames", "59,60", "--output", saved_jpeg)
        assert old_cli["frame_context"] == old_sheet["frame_context"] and old_cli["saved_revision"] == 3
        assert saved_jpeg.read_bytes() == image.read_bytes()
        assert ff("-i", image, "-pix_fmt", "rgb24", "-f", "rawvideo", "-") == samples_pixels
        movie = root / "命名版.mp4"
        info = cli("preview", pid, 8, "--saved-revision", 3, "--output", movie)
        assert info["saved_revision"] == 3 and info["revision"] == 8
        check(movie, 120, (640, 360))
        assert color_at(movie, 3, 45, 45)[0] < 40
        call("get_timeline", id=pid, saved_revision=3, error="invalid_arguments")
        call("get_timeline", **saved, view="reviews", error="invalid_arguments")
        call("preview_timeline", **saved, ops=changes, error="invalid_arguments")
        for tool in ("get_timeline", "preview_timeline"):
            call(tool, id=pid, revision=8, saved_revision=2, error="invalid_request")
            call(tool, id=pid, revision=7, saved_revision=3, error="conflict")
        assert cli("show", pid) == current and len(call("list_tasks")["items"]) == 1
        # Branching should neither restore the source nor ship its history to
        # the agent. Invalid or stale requests must leave no orphan projects.
        projects = call("list_timelines")["items"]
        call("branch_timeline", **saved, dry_run=True, error="invalid_arguments")
        call("branch_timeline", id=pid, revision=8, error="invalid_arguments")
        call("branch_timeline", **saved, title="  ", error="invalid_request")
        call("branch_timeline", **saved, title="", error="invalid_request")
        call("branch_timeline", id=pid, revision=8, saved_revision=2, error="invalid_request")
        cli("branch-version", pid, 7, 3, error="conflict")
        assert call("list_timelines")["items"] == projects
        branch = call("branch_timeline", **saved, title="横版重剪")
        assert branch["based_on"] == dict(id=pid, revision=8, version=3)
        assert branch["revision"] == 1 and branch["id"] != pid and branch["frames"] == 120
        assert "timeline" not in branch and "transcript" not in branch
        copy = cli("show", branch["id"])
        assert copy["timeline"] == dict(original["timeline"], title="横版重剪")
        assert copy["based_on"] == branch["based_on"] and not copy["versions"]
        assert not copy["review_pins"] and copy["undo"] == copy["redo"] == 0
        second = cli("branch-version", pid, 8, 7)
        assert second["based_on"] == dict(id=pid, revision=8, version=7)
        assert second["title"].startswith("短版 · ") and second["frames"] == 60
        assert second["id"] not in (copy["id"], pid)
        assert len(call("list_timelines")["items"]) == len(projects) + 2
        call("edit_timeline", id=copy["id"], revision=1, ops=changes, summary=True)
        assert cli("show", pid) == current
        restored = cli("restore-version", pid, 8, 3)
        assert restored["timeline"] == original["timeline"]
        assert cli("undo", pid, 9)["timeline"] == current["timeline"]
        check_preview_conflicts(root, http, base, cli, call, copy["id"])
    finally:
        proc.stdin.close()
        proc.wait(timeout=10)


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        fixtures(folder)
        with server(binary, folder) as (http, url):
            exercise(binary, folder, http, url)
    print("PASS: agent timeline pages, reviewed edits, CLI pipes, named cuts and rendered previews")

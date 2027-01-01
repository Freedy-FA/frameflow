"""Run the stdio handshake and both clients against a loopback HTTP fixture."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
import sys
import tempfile
from threading import Event, Thread
import warnings
from zipfile import ZipFile

PROJECT = "00000000-0000-4000-8000-000000000001"
EXPORT = "00000000-0000-4000-8000-000000000002"
OTHER = "00000000-0000-4000-8000-000000000003"


def task_summary(**changes):
    task = dict(id=EXPORT, title="Fixture", updated_at="2026-12-31T00:00:00Z",
                stage="ready", busy=False, last_error=None, output_path="movie.mp4")
    task.update(changes)
    return task


def handoff_zip(case, aspects):
    data = BytesIO()
    with ZipFile(data, "w") as archive:
        if case == "duplicate":
            archive.writestr("square/video.mp4", b"earlier copy")
        for index, aspect in enumerate(aspects):
            snapshot = dict(project_id=PROJECT, revision=2 if case == "mixed" and index else 1,
                            timeline=dict(aspect="landscape" if case == "misplaced" else aspect))
            archive.writestr(aspect + "/project.json", json.dumps(snapshot))
            with warnings.catch_warnings():
                warnings.filterwarnings("ignore", "Duplicate name:", UserWarning)
                archive.writestr(aspect + "/video.mp4", b"" if case == "empty" else b"movie data")
            for name in ("shots.tsv", "markers.tsv", "audio.tsv", "review.txt"):
                archive.writestr(aspect + "/" + name, b"sidecar")
        if case == "extra":
            archive.writestr("sources/original.mp4", b"not requested")
    body = data.getvalue()
    return body.replace(b"movie data", b"Movie data") if case == "crc" else body


class Fixture(BaseHTTPRequestHandler):
    def do_POST(self):
        if self.path.startswith("/old/api/studio/"):
            # Old relink handlers ignored summary=true, even after saving a
            # new project. Simulate that same reply for other compact writes.
            raw = self.rfile.read(int(self.headers["Content-Length"]))
            self.server.writes.append(self.path)
            result = dict(id=EXPORT, revision=1, frames=60, fps=30, timeline=dict(clips=[], layers=[]),
                          assets=[], transcript=[dict(text="unrequested transcript")])
            if self.path == "/old/api/studio/edits/relink?summary=true":
                assert raw == b"local fixture"
            elif self.path == "/old/api/studio/timelines?summary=true":
                assert json.loads(raw)["kind"] == "branch"
                result["based_on"] = dict(id=PROJECT, revision=2, version=1)
            else:
                assert self.path == f"/old/api/studio/timelines/{PROJECT}"
                body = json.loads(raw)
                assert body["summary"] and body["revision"] == 2
                result.update(id=PROJECT, revision=2 if body["dry_run"] else 3, dry_run=body["dry_run"])
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(result).encode())
            return
        if self.path.endswith(("/api/studio/narration", "/api/studio/music", "/api/studio/timeline-source")):
            assert self.headers["X-Frameflow"] == "studio"
            body = self.rfile.read(int(self.headers["Content-Length"]))
            if self.path.endswith("/timeline-source"):
                assert json.loads(body) == {"music": EXPORT}
                result = dict(media={"music": EXPORT}, frames=45, has_audio=True)
                if self.path.startswith("/wrong/"):
                    result["media"] = {"music": PROJECT}
                elif self.path.startswith("/bad-duration/"):
                    result["duration_seconds"] = 10
                elif self.path.startswith("/no-audio/"):
                    result["has_audio"] = False
                elif self.path.startswith("/empty/"):
                    result["frames"] = 0
            else:
                assert b'name="file"' in body and b"test audio" in body
                self.server.audio_uploads.append(self.path)
                result = dict(id="invalid" if self.path.startswith("/bad-id/") else EXPORT)
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(result).encode())
            return
        if self.path.endswith("/api/studio/edits/handoff.zip"):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            case = self.path.split("/")[1]
            ids = [EXPORT, OTHER] if case == "mixed" else [EXPORT]
            assert request == dict(tasks=ids, include_sources=False)
            body = (b"PK-incomplete" if case in ("truncated", "corrupt") else
                    handoff_zip(case, ["square", "vertical"][:len(ids)]))
            self.send_response(200)
            self.send_header("Content-Type", "application/zip")
            if case != "legacy":
                self.send_header("X-Frameflow-Handoff-Tasks", OTHER if case == "wrong-task" else ",".join(ids))
                self.send_header("X-Frameflow-Include-Sources", "true" if case == "sources" else "false")
            self.send_header("Content-Length", str(len(body) + int(self.path.startswith("/truncated/"))))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path != f"/api/studio/timelines/{PROJECT}/export":
            return self.send_error(404)
        self.server.started += 1
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert "rights_confirmed" not in body
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(dict(id=EXPORT, stage="rendering")).encode())

    def do_GET(self):
        case = self.path.split("/")[1]
        if case in ("stage", "offset", "busy", "excess", "no-render", "invalid-id"):
            task = task_summary(stage="analyzed", output_path=None)
            if case == "busy":
                task.update(stage="rendering", busy=False)
            elif case == "invalid-id":
                task.update(id="not-a-task")
            elif case == "excess":
                task.update(edit=dict(timeline={"clips": [{"caption": "private-text"}]}),
                            analysis={"shots": ["private-text"]}, publish_manifest={"note": "private-text"},
                            preview_url="private-text")
            body = task
            if "/summary?" in self.path:
                body = dict(items=[task], total=1, offset=0, next_offset=None)
                if case == "offset":
                    body.update(total=2, next_offset=0)
                if case == "excess":
                    body.update(unrequested="private-text")
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(body).encode())
            return
        if self.path.startswith(("/old/api/tasks/summary?", f"/old/api/tasks/{EXPORT}/status?")):
            # A previous server kept the export key on the latest transcode
            # but did not identify which file the returned path represented.
            task = task_summary(request_id=PROJECT, output_path="unverified-render.mp4", aspect="square")
            body = dict(items=[task], total=1, offset=0, next_offset=None) if "/summary?" in self.path else task
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(body).encode())
            return
        if self.path.partition("?")[0] == f"/old/api/studio/timelines/{PROJECT}":
            # Earlier builds ignored view, paging and review selectors.
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(dict(id=PROJECT, revision=2, timeline={}, assets=[],
                                             transcript=[dict(text="unrequested transcript")])).encode())
            return
        if self.path == f"/wrong-task/api/studio/edits/{EXPORT}/handoff/subtitles.srt":
            self.send_response(200)
            self.send_header("Content-Type", "application/x-subrip")
            self.send_header("X-Frameflow-Handoff-Tasks", OTHER)
            self.send_header("X-Frameflow-Include-Sources", "false")
            self.end_headers()
            self.wfile.write(b"1\n00:00:00,000 --> 00:00:01,000\nother cut\n\n")
            return
        if self.path == f"/api/studio/edits/{EXPORT}/handoff/subtitles.srt":
            # A second client wins the name while the first one waits on HTTP.
            self.server.winner.write_bytes(b"keep this file")
            self.send_response(200)
            self.send_header("Content-Type", "application/x-subrip; charset=utf-8")
            self.end_headers()
            self.wfile.write(b"1\n00:00:00,000 --> 00:00:01,000\ntext\n\n")
            return
        if self.path == "/api/tasks" and self.server.hold_list:
            # A job completes while another tool is waiting for its own response.
            self.server.finish.set()
            self.server.resume_list.wait(15)
        if self.path == f"/api/tasks/{EXPORT}/status?wait_seconds=30":
            self.server.polls.put(self.path)
            self.server.finish.wait(15)
            self.send_response(200)
            self.end_headers()
            try:
                self.wfile.write(json.dumps(task_summary()).encode())
            except OSError:
                pass  # A cancelled status read closes its own connection.
            return
        if self.path == f"/api/tasks/{EXPORT}/status?wait_seconds=1":
            # Simulate a stalled response even on machines with very fast FFmpeg.
            self.server.release.wait(10)
            return
        body = {
            "/api/health": b'{"status":"ok","data_dir":"test"}',
            "/api/tasks": b'[{"id":"one"},{"id":"two"}]',
            "/api/studio/timelines": b'[]',
            "/html/api/health": b'<html>unrelated application</html>',
            "/html/api/tasks": b'<html>unrelated application</html>',
            "/other/api/health": b'{"status":"ok","application":"other"}',
            "/broken/api/health": b'{"status":',
            "/scalar/api/health": b'true',
            f"/api/tasks/{EXPORT}/status?wait_seconds=5": b'<html>server restarting</html>',
            f"/api/tasks/{EXPORT}/status?wait_seconds=3":
                json.dumps(task_summary()).encode(),
        }.get(self.path)
        self.send_response(200 if body is not None else 404)
        self.end_headers()
        self.wfile.write(body if body is not None else b'{"error":"Task not found"}')

    def log_message(self, *args):
        pass


def rpc(exe, url, calls, initialize=True, timeout=15):
    messages = []
    if initialize:
        messages.extend([
            dict(jsonrpc="2.0", id="init", method="initialize", params=dict(
                protocolVersion="2025-11-25", capabilities={},
                clientInfo=dict(name="frameflow-test", version="1"))),
            dict(jsonrpc="2.0", method="notifications/initialized"),
        ])
    for index, (name, args) in enumerate(calls):
        messages.append(dict(jsonrpc="2.0", id=index, method="tools/call",
                             params=dict(name=name, arguments=args)))
    data = "".join(json.dumps(m) + "\n" for m in messages).encode()
    out = subprocess.check_output([exe.with_name("frameflow-mcp" + exe.suffix)],
                                  input=data, env=dict(os.environ, FRAMEFLOW_URL=url), timeout=timeout)
    replies = [json.loads(line) for line in out.splitlines()]
    assert [r["id"] for r in replies] == [m["id"] for m in messages if "id" in m]
    results = [r["result"] for r in replies[1 if initialize else 0:]]
    for result in results:
        structured = result["structuredContent"]
        if initialize:
            # SDK response validation rejects a bare array even for empty lists.
            assert isinstance(structured, dict), result
        assert json.loads(result["content"][0]["text"]) == structured
    return results


def check_agent_skill(exe):
    """Read both bundled guides from both clients without a running workbench."""
    skills = Path(__file__).resolve().parents[1] / ".agents/skills"
    url = "http://127.0.0.1:0"
    for folder, command, tool in (
        ("frameflow", "agent-skill", "get_agent_skill"),
        ("directing-stickman-videos", "stickman-skill", "get_stickman_skill"),
    ):
        expected = (skills / folder / "SKILL.md").read_bytes()
        with tempfile.TemporaryDirectory() as tmp:
            output = subprocess.check_output([exe, "--server", url, command], cwd=tmp, timeout=10)
            assert output == expected and not list(Path(tmp).iterdir()), command
        guide, invalid = rpc(exe, url, [(tool, {}), (tool, {"path": "other.md"})])
        assert not guide["isError"] and guide["structuredContent"]["markdown"].encode() == expected, tool
        assert invalid["isError"] and invalid["structuredContent"]["code"] == "invalid_arguments", tool


def check_concurrent(exe, url, server):
    """Use gates instead of guessing how long a busy machine takes to reply."""
    before = server.started
    server.polls, server.finish = Queue(), Event()
    server.hold_list, server.resume_list = False, Event()
    proc = subprocess.Popen([exe.with_name("frameflow-mcp" + exe.suffix)],
                            stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            env=dict(os.environ, FRAMEFLOW_URL=url))
    replies = Queue()

    def collect():
        for line in proc.stdout:
            replies.put(json.loads(line))

    def send(method, request_id=None, **params):
        message = dict(jsonrpc="2.0", method=method, params=params)
        if request_id is not None:
            message["id"] = request_id
        proc.stdin.write(json.dumps(message).encode() + b"\n")
        proc.stdin.flush()

    def receive(request_id):
        reply = replies.get(timeout=6)
        assert reply["id"] == request_id, reply
        return reply["result"]

    reader = Thread(target=collect, daemon=True)
    reader.start()
    try:
        send("initialize", 1, protocolVersion="2025-11-25", capabilities={},
             clientInfo=dict(name="concurrency", version="1"))
        assert "get_agent_skill" in receive(1)["instructions"]
        send("notifications/initialized")
        send("tools/list", "catalog")
        catalog = receive("catalog")["tools"]
        retired = {"rights_confirmed", "model_consent", "approved", "confirm_publish"}
        for tool in catalog:
            schema = tool["inputSchema"]
            assert retired.isdisjoint(schema["properties"]) and retired.isdisjoint(schema.get("required", [])), tool
        names = [tool["name"] for tool in catalog]
        assert names.count("get_agent_skill") == 1 and "list_video_skills" in names
        assert names.count("install_skill_materials") == 1
        export = dict(id=PROJECT, revision=1, wait_seconds=30)
        send("tools/call", "42", name="export_timeline", arguments=export)
        server.polls.get(timeout=6)
        send("tools/call", 42, name="wait_task", arguments=dict(id=EXPORT, timeout_seconds=30))
        server.polls.get(timeout=6)
        # Both waits are blocked. Ping, other tools and a fast wait can still finish.
        send("ping", 3)
        assert receive(3) == {}
        send("tools/call", 4, name="health", arguments={})
        assert receive(4)["structuredContent"]["status"] == "ok"
        send("tools/call", 5, name="wait_task", arguments=dict(id=EXPORT, timeout_seconds=3))
        assert receive(5)["structuredContent"]["stage"] == "ready"
        # Reject excess waits before submitting the job, and free slots on cancel.
        for i in range(10, 24):
            send("tools/call", i, name="wait_task", arguments=dict(id=EXPORT, timeout_seconds=30))
            server.polls.get(timeout=6)
        send("tools/call", 24, name="export_timeline", arguments=export)
        rejected = receive(24)
        assert rejected["isError"] and rejected["structuredContent"]["code"] == "wait_limit"
        assert rejected["structuredContent"]["limit"] == 16 and server.started == before + 1
        for i in range(10, 24):
            send("notifications/cancelled", requestId=i)
        # Only the JSON-RPC ID matches, never the task UUID or a stringified number.
        send("notifications/cancelled", requestId=EXPORT)
        send("notifications/cancelled", requestId=42)
        send("tools/call", 6, name="wait_task", arguments=dict(id=EXPORT, timeout_seconds=3))
        assert receive(6)["structuredContent"]["stage"] == "ready"
        server.hold_list = True
        send("tools/call", 7, name="list_tasks", arguments={})
        result = receive("42")
        assert not result["isError"] and result["structuredContent"]["id"] == EXPORT
        # The list call is still blocked. Cancel an export queued behind
        # it, then verify the heartbeat and a following read are not lost.
        send("tools/call", 8, name="export_timeline", arguments=export)
        send("notifications/cancelled", requestId=8)
        send("tools/call", 9, name="health", arguments={})
        send("ping", 25)
        assert receive(25) == {} and server.started == before + 1
        proc.stdin.close()
        server.resume_list.set()
        assert len(receive(7)["structuredContent"]["items"]) == 2
        assert receive(9)["structuredContent"]["status"] == "ok"
        assert proc.wait(timeout=6) == 0 and server.started == before + 1
        reader.join(timeout=6)
        assert not reader.is_alive() and replies.empty()
    finally:
        server.hold_list = False
        server.resume_list.set()
        server.finish.set()
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=6)
        reader.join(timeout=6)
        proc.stdin.close()
        proc.stdout.close()


def check_audio(exe, url, server):
    server.audio_uploads = []
    with tempfile.TemporaryDirectory() as tmp:
        audio = Path(tmp) / "test.wav"
        audio.write_bytes(b"test audio")
        args = dict(file=str(audio), kind="music", volume=0)
        # Old workbenches have frame counts but no fractional seconds.
        old, = rpc(exe, url, [("import_audio", args)])
        data = old["structuredContent"]
        assert not old["isError"] and data["duration_seconds"] == 1.5
        assert data["ops"][0]["item"]["content"]["volume"] == 0
        assert server.audio_uploads == ["/api/studio/music"]
        for prefix in ("wrong", "bad-duration", "no-audio", "empty", "bad-id"):
            server.audio_uploads.clear()
            base = f"{url}/{prefix}"
            failed, = rpc(exe, base, [("import_audio", args)])
            cli = subprocess.run([exe, "--server", base, "--json-errors", "import-audio", audio], capture_output=True, timeout=10)
            assert failed["isError"] and cli.returncode and not cli.stdout
            for error in (failed["structuredContent"], json.loads(cli.stderr)):
                assert error["code"] == "invalid_response" and "ops" not in error, error
                assert error.get("audio_id") == (None if prefix == "bad-id" else EXPORT), error
            assert server.audio_uploads == [f"/{prefix}/api/studio/{k}" for k in ("music", "narration")]


def check_summary_writes(exe, url, server):
    server.writes = []
    with tempfile.TemporaryDirectory() as tmp:
        archive = Path(tmp) / "local.zip"
        archive.write_bytes(b"local fixture")
        ops = [dict(op="set", clip=1, volume=35)]
        for name, args, flags, project in [
            ("relink_timeline", dict(file=str(archive)),
             ["relink", archive], EXPORT),
            ("branch_timeline", dict(id=PROJECT, revision=2, saved_revision=1),
             ["branch-version", PROJECT, "2", "1"], EXPORT),
            ("edit_timeline", dict(id=PROJECT, revision=2, ops=ops, dry_run=True, summary=True),
             ["apply", PROJECT, "2", "-", "--dry-run", "--summary"], None),
            ("edit_timeline", dict(id=PROJECT, revision=2, ops=ops, dry_run=False, summary=True),
             ["apply", PROJECT, "2", "-", "--summary"], PROJECT),
        ]:
            before = len(server.writes)
            result, = rpc(exe, url, [(name, args)])
            proc = subprocess.run([exe, "--server", url, "--json-errors", "timeline", *flags],
                                  input=json.dumps(ops).encode(), capture_output=True, timeout=10)
            assert len(server.writes) == before + 2, name
            assert proc.returncode and not proc.stdout and result["isError"], name
            assert b"unrequested transcript" not in proc.stderr and "unrequested transcript" not in str(result)
            for error in (result["structuredContent"], json.loads(proc.stderr)):
                assert error["code"] == "invalid_response" and error.get("project_id") == project, error
                if project:
                    assert "Do not" in error["hint"]


def check_task_summaries(exe, url):
    page = ("list_tasks", dict(limit=1), ["list", "--limit", "1"])
    single = ("get_task", dict(id=EXPORT, summary=True), ["get", EXPORT, "--summary"])
    wait = ("wait_task", dict(id=EXPORT), ["wait", EXPORT])
    for case, (name, args, flags) in [
        ("stage", ("list_tasks", dict(stage="ready"), ["list", "--stage", "ready"])),
        ("offset", page), ("invalid-id", page), ("busy", page), ("busy", single), ("busy", wait),
        ("no-render", ("wait_task", dict(id=EXPORT, latest_render=True), ["wait", EXPORT, "--latest-render"])),
        ("excess", page), ("excess", single), ("excess", wait),
    ]:
        base = f"{url}/{case}"
        response, = rpc(exe, base, [(name, args)])
        proc = subprocess.run([exe, "--server", base, "--json-errors", *flags], capture_output=True, timeout=10)
        assert "private-text" not in str(response) and b"private-text" not in proc.stdout + proc.stderr
        if case == "excess":
            expected = task_summary(stage="analyzed", output_path=None)
            if name == "list_tasks":
                expected = dict(items=[expected], total=1, offset=0, next_offset=None)
            assert not proc.returncode and not response["isError"]
            assert json.loads(proc.stdout) == response["structuredContent"] == expected
        else:
            assert proc.returncode and not proc.stdout and response["isError"], (case, proc, response)
            for error in (json.loads(proc.stderr), response["structuredContent"]):
                assert error["code"] == ("output_unavailable" if case == "no-render" else "invalid_response")
                if name == "wait_task":
                    assert error["task_id"] == EXPORT and error.get("latest_render") == args.get("latest_render")


def check(exe, url, server):
    check_concurrent(exe, url, server)
    check_audio(exe, url, server)
    check_task_summaries(exe, url)
    legacy_url = url + "/old"
    check_summary_writes(exe, legacy_url, server)
    for name, args, flags in [
        ("list_tasks", dict(request_id=PROJECT), ["list", "--request-id", PROJECT]),
        ("get_task", dict(id=EXPORT, summary=True), ["get", EXPORT, "--summary"]),
        ("wait_task", dict(id=EXPORT), ["wait", EXPORT]),
        ("wait_task", dict(id=EXPORT, latest_render=True), ["wait", EXPORT, "--latest-render"]),
    ]:
        response, = rpc(exe, legacy_url, [(name, args)])
        proc = subprocess.run([exe, "--server", legacy_url, "--json-errors", *flags],
                              capture_output=True, timeout=10)
        assert proc.returncode and not proc.stdout and response["isError"]
        for error in (response["structuredContent"], json.loads(proc.stderr)):
            assert error["code"] == "invalid_response" and "unverified-render" not in str(error), error
            if name == "wait_task":
                assert error["task_id"] == EXPORT and error.get("latest_render") == args.get("latest_render")
    for options, flags in [(dict(view="summary"), ["--view", "summary"]),
                           (dict(view="clips"), ["--view", "clips"]),
                           (dict(view="layers"), ["--view", "layers"]),
                           (dict(view="versions"), ["--view", "versions"]),
                           (dict(view="reviews"), ["--view", "reviews"]),
                           (dict(view="transcript"), ["--view", "transcript"]),
                           (dict(review_number=1), ["--review-number", "1"]),
                           (dict(review_id=EXPORT), ["--review-id", EXPORT]),
                           (dict(query="missing"), ["--query", "missing"]),
                           (dict(limit=1), ["--limit", "1"])]:
        response, = rpc(exe, legacy_url, [("get_timeline", dict(id=PROJECT, revision=2, **options))])
        assert response["isError"] and "unrequested transcript" not in str(response)
        proc = subprocess.run([exe, "--server", legacy_url, "--json-errors", "timeline", "show",
                               PROJECT, "--revision", "2", *flags], capture_output=True, timeout=10)
        assert proc.returncode and not proc.stdout and b"unrequested transcript" not in proc.stderr
        for error in (response["structuredContent"], json.loads(proc.stderr)):
            assert error["code"] == "invalid_response", error
    full, = rpc(exe, legacy_url, [("get_timeline", dict(id=PROJECT, view="full"))])
    assert not full["isError"] and full["structuredContent"]["transcript"]
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        for case in ("truncated", "corrupt", "empty", "crc", "extra", "duplicate", "misplaced", "mixed",
                     "sources", "wrong-task"):
            code = "transport_error" if case == "truncated" else "invalid_response"
            ids = [EXPORT, OTHER] if case == "mixed" else [EXPORT]
            base = f"{url}/{case}"
            for ext in (["zip", "srt"] if case == "wrong-task" else ["zip"]):
                dst = folder / ("handoff." + ext)
                failed, = rpc(exe, base, [("save_handoff", dict(tasks=ids, output=str(dst)))])
                assert failed["isError"] and failed["structuredContent"]["code"] == code, (case, failed)
                assert not list(folder.iterdir())
                proc = subprocess.run([exe, "--server", base, "--json-errors", "timeline", "handoff", *ids,
                                       "--output", dst], capture_output=True, timeout=10)
                assert proc.returncode and not proc.stdout and json.loads(proc.stderr)["code"] == code, (case, proc)
                assert not list(folder.iterdir())
        # Older servers do not return selection headers. Still check their archive.
        legacy = folder / "legacy.zip"
        saved, = rpc(exe, url + "/legacy", [("save_handoff", dict(tasks=[EXPORT], output=str(legacy)))])
        assert not saved["isError"] and saved["structuredContent"]["tasks"] == [EXPORT]
        with ZipFile(legacy) as archive:
            assert archive.read("square/video.mp4") == b"movie data"
        legacy.unlink()
        server.winner = folder / "race.srt"
        cli = subprocess.run([exe, "--server", url, "--json-errors", "timeline", "handoff", EXPORT,
                              "--output", server.winner], capture_output=True, timeout=10)
        assert cli.returncode and not cli.stdout and json.loads(cli.stderr)["code"] == "io_error", cli
        assert list(folder.iterdir()) == [server.winner] and server.winner.read_bytes() == b"keep this file"
    tasks = [{"id": "one"}, {"id": "two"}]
    rows = rpc(exe, url, [("list_tasks", {}), ("list_timelines", {}),
                          ("get_task", {"id": "00000000-0000-4000-8000-000000000000"}),
                          ("health", {})])
    assert [r["isError"] for r in rows] == [False, False, True, False], rows
    assert rows[0]["structuredContent"] == {"items": tasks}
    assert rows[1]["structuredContent"] == {"items": []}
    assert rows[2]["structuredContent"]["http_status"] == 404
    assert rows[3]["structuredContent"] == {"status": "ok", "data_dir": "test"}
    legacy = rpc(exe, url, [("wait_task", dict(id=EXPORT, timeout_seconds=3)),
                            ("list_tasks", {})], initialize=False)
    assert legacy[0]["structuredContent"]["stage"] == "ready"
    assert legacy[1]["structuredContent"] == tasks
    # Accept retired booleans from older MCP clients without weakening other validation.
    before = server.started
    args = dict(id=PROJECT, revision=1)
    old, malformed, unrelated = rpc(exe, url, [
        ("export_timeline", dict(args, rights_confirmed=True)),
        ("export_timeline", dict(args, rights_confirmed="true")),
        ("export_timeline", dict(args, confirm_publish=True)),
    ])
    assert not old["isError"] and old["structuredContent"]["id"] == EXPORT, old
    for result in (malformed, unrelated):
        assert result["isError"] and result["structuredContent"]["code"] == "invalid_arguments", result
    assert server.started == before + 1
    # The fixture acknowledges the POST without the supplied request_id.
    # Neither client should report success or blindly submit a second job.
    keyed = dict(id=PROJECT, revision=1, request_id=PROJECT)
    before = server.started
    response, = rpc(exe, url, [("export_timeline", keyed)])
    assert response["isError"]
    cli = subprocess.run([exe, "--server", url, "--json-errors", "timeline", "export", PROJECT,
                          "1", "--request-id", PROJECT],
                         capture_output=True, timeout=10)
    assert cli.returncode and not cli.stdout
    for error in (json.loads(cli.stderr), response["structuredContent"]):
        assert error["code"] == "invalid_response" and error["request_id"] == PROJECT, error
    assert server.started == before + 2
    # The export was accepted. Even if polling subsequently breaks, recover
    # the new task ID without parsing an error message or starting another job.
    export = dict(id=PROJECT, revision=1, wait_seconds=5)
    result, = rpc(exe, url, [("export_timeline", export)])
    assert result["isError"] and result["structuredContent"]["code"] == "invalid_response", result
    assert result["structuredContent"]["task_id"] == EXPORT
    cli = subprocess.run([exe, "--server", url, "--json-errors", "timeline", "export", PROJECT,
                          "1", "--wait", "--timeout-seconds", "5"],
                         capture_output=True, timeout=10)
    assert cli.returncode and not cli.stdout and json.loads(cli.stderr)["task_id"] == EXPORT
    before = server.started
    try:
        expired, = rpc(exe, url, [("export_timeline", dict(export, wait_seconds=1))])
        assert expired["isError"] and expired["structuredContent"]["code"] == "wait_timeout"
        assert expired["structuredContent"]["task_id"] == EXPORT
        cli = subprocess.run([exe, "--server", url, "--json-errors", "wait", EXPORT,
                              "--timeout-seconds", "1"], capture_output=True, timeout=6)
        assert cli.returncode and not cli.stdout
        details = json.loads(cli.stderr)
        assert details["code"] == "wait_timeout" and details["task_id"] == EXPORT
    finally:
        server.release.set()
    done, = rpc(exe, url, [("wait_task", dict(id=EXPORT, timeout_seconds=3))])
    assert not done["isError"] and done["structuredContent"]["stage"] == "ready"
    assert server.started == before + 1
    for path, command, tool in [("html", "health", "health"), ("html", "list", "list_tasks"),
                                ("other", "health", "health"), ("broken", "health", "health"),
                                ("scalar", "health", "health")]:
        base = f"{url}/{path}"
        cli = subprocess.run([exe, "--server", base, "--json-errors", command],
                             capture_output=True, timeout=10)
        assert cli.returncode and not cli.stdout, cli
        result, = rpc(exe, base, [(tool, {})])
        assert result["isError"], result
        for error in (json.loads(cli.stderr), result["structuredContent"]):
            assert error["code"] == "invalid_response", error
            assert "FRAMEFLOW_URL" in error["hint"] and "unrelated" not in error["message"]


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    check_agent_skill(binary)
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.started = 0
        server.release = Event()
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            check(binary, f"http://127.0.0.1:{server.server_port}", server)
        finally:
            server.shutdown()
            worker.join()
    print("Agent skill, MCP session, concurrent waits, cancellation, legacy JSON lines and wrong-service errors passed")

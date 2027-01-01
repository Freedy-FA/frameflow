"""Exercise the compact task workflow through the actual CLI and MCP binaries."""
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from uuid import uuid4
from zipfile import ZipFile

from jsonschema import Draft7Validator
from editor_smoke import check, fixtures, server


def lose_export_response(exe, http, base, project, revision):
    """Forward one real POST, then close the loopback connection before replying."""
    key = str(uuid4())
    accepted = []

    class DropResponse(BaseHTTPRequestHandler):
        def do_POST(self):
            assert self.path == f"/api/studio/timelines/{project}/export"
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            assert body["request_id"] == key
            response = http.post(base + self.path, json=body, timeout=15)
            response.raise_for_status()
            accepted.append(response.json()["id"])
            self.close_connection = True

    with HTTPServer(("127.0.0.1", 0), DropResponse) as proxy, ThreadPoolExecutor(1) as pool:
        proxy.timeout = 10
        handled = pool.submit(proxy.handle_request)
        proc = subprocess.run([exe, "--json-errors", "--server", f"http://127.0.0.1:{proxy.server_port}",
                               "timeline", "export", project, str(revision), "--request-id", key,
                               "--rights-confirmed"], capture_output=True, timeout=25)
        handled.result(timeout=20)
    assert len(accepted) == 1 and proc.returncode and not proc.stdout, proc
    error = json.loads(proc.stderr)
    assert error["request_id"] == key and error["code"] == "transport_error", error
    return key, accepted[0]


def exercise(exe, root, http, base):
    # Both clients run outside the server's working directory.
    env = dict(os.environ, FRAMEFLOW_URL=base)
    mcp = exe.with_name("frameflow-mcp" + exe.suffix)

    def cli(*args, error=None):
        proc = subprocess.run([exe, "--json-errors", *map(str, args)], env=env, capture_output=True, timeout=60)
        if error:
            assert proc.returncode and not proc.stdout, proc
            details = json.loads(proc.stderr)
            assert details["code"] == error and details["hint"], details
            return details
        assert proc.returncode == 0, proc.stderr
        return json.loads(proc.stdout)

    def call(name, error=None, **arguments):
        if error != "invalid_arguments":
            Draft7Validator(schemas[name]).validate(arguments)
        messages = [dict(jsonrpc="2.0", id=1, method="initialize", params=dict(protocolVersion="2025-06-18")),
                    dict(jsonrpc="2.0", method="notifications/initialized"),
                    dict(jsonrpc="2.0", id=2, method="tools/call", params=dict(name=name, arguments=arguments))]
        data = "".join(json.dumps(r) + "\n" for r in messages).encode()
        output = subprocess.check_output([mcp], input=data, env=env, timeout=45)
        init, resp = map(json.loads, output.splitlines())
        assert init["id"] == 1 and resp["id"] == 2
        result = resp["result"]
        assert result["isError"] == bool(error), result
        value = result["structuredContent"]
        assert isinstance(value, dict) and json.loads(result["content"][0]["text"]) == value
        if error:
            assert value["code"] == error and value["hint"], value
        return value

    request = b'{"jsonrpc":"2.0","method":"tools/list","id":1}' + b"\n"
    tools = json.loads(subprocess.check_output([mcp], input=request, env=env, timeout=10))["result"]["tools"]
    schemas = {row["name"]: row["inputSchema"] for row in tools}
    for schema in schemas.values():
        Draft7Validator.check_schema(schema)

    health = call("health")
    assert health == cli("health")
    library = Path(health["data_dir_absolute"])
    assert library.is_absolute() and library.samefile(root / health["data_dir"])
    assert cli("list") == [] and call("list_tasks") == {"items": []}
    assert cli("list", "--summary") == dict(total=0, items=[], offset=0, next_offset=None)
    cli("list", "--limit", 0, error="invalid_arguments")
    cli("wait", str(uuid4()), "--timeout-seconds", 0, error="invalid_arguments")
    assert call("wait_task", id=str(uuid4()), error="not_found")["http_status"] == 404

    original = call("import_video", file=str(root / "source.mp4"), rights_confirmed=True)
    tid = original["id"]

    def check_no_render(stage):
        # An idle import or analysis is a valid wait result, but cannot
        # satisfy a request for a transcode that has never been started.
        assert cli("wait", tid)["stage"] == stage
        status = http.get(base + f"/api/tasks/{tid}/status?latest_render=true", timeout=5).json()
        assert status["stage"] == stage and status["output_error"] and status["output_path"] is None
        missing = cli("wait", tid, "--latest-render", error="output_unavailable")
        assert missing["task_id"] == tid and missing["latest_render"]
        assert call("wait_task", id=tid, latest_render=True, error="output_unavailable") == missing

    check_no_render("imported")
    for seconds in (0, 31, "15"):
        call("analyze_video", id=tid, wait_seconds=seconds, error="invalid_arguments")
    assert cli("get", tid) == original
    analyzed = cli("analyze", tid, "--wait", "--timeout-seconds", 30)
    check_no_render("analyzed")
    assert analyzed == call("get_task", id=tid, summary=True) == cli("wait", tid)
    assert analyzed["stage"] == "analyzed" and analyzed["shot_count"] > 0 and not analyzed["busy"]
    assert analyzed["output_path"] is None and "analysis" not in analyzed
    assert call("get_task", id=tid)["analysis"]["shots"]
    p = cli("timeline", "new", tid, "--original")
    edit = dict(id=p["id"], revision=p["revision"],
                ops=[dict(op="set", clip=1, volume=80, caption="已核对的灯塔台词")])
    for invalid in [dict(dry_run="true"), dict(dry_run=1), dict(dryRun=True)]:
        call("edit_timeline", **edit, **invalid, error="invalid_arguments")
    assert call("edit_timeline", **edit, dry_run=True)["dry_run"]
    assert cli("timeline", "show", p["id"]) == p
    cut = call("edit_timeline", **edit)
    assert call("edit_timeline", **edit, error="conflict")["http_status"] == 409
    assert cli("timeline", "undo", p["id"], p["revision"], error="conflict")["http_status"] == 409

    export = dict(id=p["id"], revision=cut["revision"], rights_confirmed=True,
                  aspect="square", request_id=str(uuid4()))
    call("export_timeline", **export, wait_seconds=-1, error="invalid_arguments")
    for invalid in ["", "not-a-uuid", None]:
        call("export_timeline", **dict(export, request_id=invalid), error="invalid_arguments")
    endpoint = base + f"/api/studio/timelines/{p['id']}/export"
    body = {key: value for key, value in export.items() if key != "id"}
    assert http.post(endpoint, json=dict(body, request_id=None), timeout=5).status_code == 422
    assert len(cli("list")) == 1
    assert cli("list", "--request-id", export["request_id"])["total"] == 0
    call("list_tasks", request_id="invalid", error="invalid_arguments")

    # Simultaneous retries must produce one task.
    cmd = ["timeline", "export", p["id"], cut["revision"], "--rights-confirmed",
           "--aspect", "square", "--request-id", export["request_id"]]
    with ThreadPoolExecutor(max_workers=4) as pool:
        starts = list(pool.map(lambda i: cli(*cmd) if i % 2 else call("export_timeline", **export), range(4)))
    done = call("export_timeline", **export, wait_seconds=30)
    assert all(t["id"] == done["id"] and t["request_id"] == export["request_id"] for t in starts)
    assert done["request_id"] == export["request_id"] and done["aspect"] == "square"
    lookup = cli("list", "--request-id", export["request_id"])
    assert lookup == call("list_tasks", request_id=export["request_id"])
    assert lookup["total"] == 1 and lookup["items"][0]["id"] == done["id"]
    assert call("list_tasks", request_id=export["request_id"], stage="failed")["total"] == 0
    assert cli(*cmd, "--wait") == done
    for change in [dict(id=str(uuid4())), dict(revision=1), dict(aspect="vertical")]:
        call("export_timeline", **dict(export, **change), error="conflict")
    assert http.post(endpoint, json=dict(body, rights_confirmed=False), timeout=5).status_code == 400
    # Omitting aspect here requests the original landscape canvas, not square.
    assert cli("timeline", "export", p["id"], cut["revision"], "--rights-confirmed",
               "--request-id", export["request_id"], error="conflict")["http_status"] == 409
    assert done["project_id"] == p["id"] and done["revision"] == cut["revision"]
    assert done["stage"] == "ready" and "edit" not in done and not done["busy"]
    assert done["output_kind"] == "timeline_export"
    assert done == cli("get", done["id"], "--summary") == call("wait_task", id=done["id"])
    # An explicit render wait must not silently deliver the only available
    # file (the original export) before the first transcode.
    absent = call("wait_task", id=done["id"], latest_render=True, error="output_unavailable")
    assert absent["latest_render"] and absent["task_id"] == done["id"]
    assert cli("wait", done["id"], "--latest-render", error="output_unavailable") == absent
    movie = Path(done["output_path"])
    assert movie.is_absolute() and movie.is_file()
    assert http.get(done["preview_url"], timeout=10).content == movie.read_bytes()
    check(movie, 120, (1080, 1080))
    assert call("get_timeline", id=p["id"]) == cut and cut["timeline"]["aspect"] == "landscape"
    full = cli("get", done["id"])
    assert full["edit"]["timeline"]["aspect"] == "square" and full["rendered_path"] is None

    page = call("list_tasks", limit=1)
    assert page["total"] == 2 and page["next_offset"] == 1 and page["items"][0]["id"] == done["id"]
    assert "edit" not in page["items"][0]
    page2 = cli("list", "--offset", 1, "--limit", 1)
    assert page2["next_offset"] is None and page2["items"] == [analyzed]
    assert cli("list", "--stage", "ready") == call("list_tasks", stage="ready")
    assert cli("list", "--offset", 10)["items"] == []
    assert len(cli("list")) == 2
    assert http.get(base + "/api/tasks/summary?limit=101").status_code == 400
    assert http.get(base + f"/api/tasks/{tid}/status?wait_seconds=31").status_code == 400

    # Missing and empty outputs should not be advertised as playable. This
    # diagnostic must be reversible without changing history or re-rendering.
    moved = movie.rename(movie.with_suffix(".moved"))
    for empty in (False, True):
        if empty:
            movie.touch()
        missing = call("get_task", id=done["id"], summary=True)
        assert missing["output_error"] and missing["output_path"] is None and "preview_url" not in missing
        assert cli("list", "--stage", "ready")["items"] == [missing]
        assert cli("wait", done["id"], error="output_unavailable")["task_id"] == done["id"]
        assert call("wait_task", id=done["id"], error="output_unavailable")["task_id"] == done["id"]
        assert cli("get", done["id"]) == full
    moved.replace(movie)
    assert cli("wait", done["id"]) == done

    key, expected = lose_export_response(exe, http, base, p["id"], cut["revision"])
    found = call("list_tasks", request_id=key)
    assert found["total"] == 1 and found["items"][0]["id"] == expected
    recovered = cli("wait", expected, "--timeout-seconds", 30)
    assert recovered["aspect"] == "landscape" and recovered["id"] != done["id"]
    replay = dict(export, request_id=key, aspect="landscape")
    assert call("export_timeline", **replay, wait_seconds=30) == recovered
    assert cli("list", "--stage", "ready")["total"] == 2

    # An ordinary render can change a timeline task's default preview.
    # Its new canvas must not be mistaken for the original keyed export.
    changed = cli("render", expected, "square", "--wait")
    assert changed["output_kind"] == "render"
    assert changed["aspect"] == "square" and changed["output_path"] != recovered["output_path"]
    original_movie = Path(recovered["output_path"])
    rendered_movie = Path(changed["output_path"])
    check(original_movie, 120, (1920, 1080))
    check(rendered_movie, 120, (1080, 1080))
    assert http.get(recovered["preview_url"], timeout=10).content == original_movie.read_bytes()
    assert http.get(changed["preview_url"], timeout=10).content == rendered_movie.read_bytes()
    assert changed["preview_url"].endswith("/preview?render_id=" + changed["render_id"])
    assert http.get(changed["preview_url"] + "&original=true", timeout=5).status_code == 400
    assert http.get(base + f"/api/tasks/{tid}/preview?render_id={changed['render_id']}",
                    timeout=5).status_code == 409
    assert cli("wait", expected, "--latest-render") == call("wait_task", id=expected, latest_render=True) == changed
    found = cli("list", "--request-id", key)
    assert found == call("list_tasks", request_id=key)
    for item in [found["items"][0], cli("wait", expected), call("wait_task", id=expected),
                 cli("get", expected, "--summary"), call("get_task", id=expected, summary=True)]:
        assert item["request_id"] == key and item["aspect"] == "landscape"
        assert item["output_kind"] == "timeline_export"
        assert item["output_path"] == str(original_movie)
        if "preview_url" in item:
            assert item["preview_url"] == recovered["preview_url"]
    moved = original_movie.rename(original_movie.with_suffix(".moved"))
    try:
        assert cli("list", "--request-id", key)["items"][0]["output_error"]
        call("wait_task", id=expected, error="output_unavailable")
        assert http.get(recovered["preview_url"], timeout=10).status_code == 404
        assert cli("wait", expected, "--latest-render") == changed
    finally:
        moved.replace(original_movie)
    moved_render = rendered_movie.rename(rendered_movie.with_suffix(".moved"))
    try:
        assert cli("wait", expected, "--latest-render", error="output_unavailable")["latest_render"]
        assert cli("wait", expected)["output_path"] == str(original_movie)
    finally:
        moved_render.replace(rendered_movie)
    rerendered = call("render_video", id=expected, aspect="vertical", wait_seconds=30)
    assert rerendered["aspect"] == "vertical" and rerendered["output_path"] != changed["output_path"]
    assert rerendered["render_id"] != changed["render_id"]
    assert http.get(changed["preview_url"], timeout=5).status_code == 409
    current = Path(rerendered["output_path"]).read_bytes()
    assert http.get(rerendered["preview_url"], timeout=10).content == current
    assert http.get(base + f"/api/tasks/{expected}/preview", timeout=10).content == current
    assert http.get(recovered["preview_url"], timeout=10).content == original_movie.read_bytes()
    part = http.get(rerendered["preview_url"], headers={"Range": "bytes=0-11"}, timeout=5)
    assert part.status_code == 206 and part.content == current[:12]
    assert cli("wait", expected)["output_path"] == str(original_movie)
    call("export_timeline", **replay, error="conflict")

    # Deliver the timeline's two original exports, including the landscape
    # movie despite its later square transcode. Neither client should expose
    # raw source media or put an entire transcript/ZIP into the tool response.
    ids = [done["id"], expected]
    target = root / "两个 画幅.zip"
    bundle = call("save_handoff", tasks=ids, output=str(target))
    assert bundle == dict(tasks=ids, format="zip", bytes=target.stat().st_size, output_path=str(target))
    with ZipFile(target) as archive:
        assert archive.testzip() is None
        assert {name.split("/")[0] for name in archive.namelist()} == {"square", "landscape"}
        for export in (done, recovered):
            folder = export["aspect"] + "/"
            assert archive.read(folder + "video.mp4") == Path(export["output_path"]).read_bytes()
            snapshot = json.loads(archive.read(folder + "project.json"))
            assert snapshot["project_id"] == p["id"] and snapshot["revision"] == cut["revision"]
            assert snapshot["timeline"]["aspect"] == export["aspect"]
        subtitles = archive.read("square/subtitles.srt")
        assert "已核对的灯塔台词" in subtitles.decode() and archive.read("landscape/subtitles.srt") == subtitles
    srt = root / "已核对的台词.SRT"
    saved = cli("timeline", "handoff", expected, "--output", srt)
    assert saved == dict(tasks=[expected], format="srt", bytes=len(subtitles), output_path=str(srt))
    assert srt.read_bytes() == subtitles
    old = target.read_bytes()
    cli("timeline", "handoff", *ids, "--output", target, error="invalid_arguments")
    call("save_handoff", tasks=ids, output=str(target), error="invalid_arguments")
    assert target.read_bytes() == old
    for tasks, name in [([], "bad.zip"), ([expected]*2, "bad.zip"), (ids, "bad.srt"),
                        ([expected], "bad.mp4"), ([expected, tid, done["id"], p["id"]], "bad.zip")]:
        call("save_handoff", tasks=tasks, output=str(root/name), error="invalid_arguments")
        assert not (root/name).exists()
    call("save_handoff", tasks=[expected], output=str(root/"bad.zip"), include_sources=True,
         error="invalid_arguments")
    cli("timeline", "handoff", tid, "--output", root/"bad.zip", error="invalid_request")
    assert not (root/"bad.zip").exists()

    # A regular render writes rendered_path instead of replacing the source.
    started = cli("render", tid, "square")
    assert started["stage"] == "rendering" and "analysis" in started
    rendered = call("wait_task", id=tid, timeout_seconds=30)
    assert rendered["stage"] == "ready" and rendered["aspect"] == "square"
    task = cli("get", tid)
    assert Path(rendered["output_path"]).samefile(root / task["rendered_path"])
    assert not Path(rendered["output_path"]).samefile(root / task["file_path"])
    assert cli("wait", tid, "--latest-render") == rendered
    assert rendered["preview_url"].endswith("/preview?render_id=" + rendered["render_id"])
    # Updating the task text must not invalidate a link to the same movie.
    meta = dict(expected_updated_at=rendered["updated_at"], title="新标题", description="", tags=[])
    metadata = base + f"/api/tasks/{tid}/metadata"
    assert http.post(metadata, json=meta, timeout=5).ok
    assert http.post(metadata, json=meta, timeout=5).status_code == 409
    renamed = call("get_task", id=tid, summary=True)
    assert renamed["title"] == meta["title"] and renamed["updated_at"] != rendered["updated_at"]
    assert renamed["preview_url"] == rendered["preview_url"]
    assert http.get(renamed["preview_url"], timeout=10).content == Path(rendered["output_path"]).read_bytes()

    # Bad media fails in the worker. Neither client should mistake it for success.
    invalid = root / "bad.mp4"
    invalid.write_bytes(b"unreadable video")
    broken = cli("import", invalid, "--rights-confirmed")["id"]
    failure = cli("analyze", broken, "--wait", error="task_failed")
    assert failure["task_id"] == broken
    assert call("wait_task", id=broken, error="task_failed")["task_id"] == broken
    assert cli("wait", broken, "--latest-render", error="task_failed")["latest_render"]
    failed = call("get_task", id=broken, summary=True)
    assert failed["stage"] == "failed" and failed["last_error"] and failed["output_path"] is None
    # Advance the editor after export. A retry after a restart must still
    # recover the accepted snapshot without applying it to the new revision.
    assert cli("timeline", "undo", p["id"], cut["revision"])["revision"] > cut["revision"]
    after = root / "撤销后.srt"
    call("save_handoff", tasks=[done["id"]], output=str(after))
    assert after.read_bytes() == subtitles
    return cmd, done, recovered, changed, rerendered


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        fixtures(folder)
        with server(binary, folder) as (session, url):
            cmd, done, recovered, changed, rerendered = exercise(binary, folder, session, url)
        with server(binary, folder) as (session, url):
            retry = json.loads(subprocess.check_output(
                [binary, "--server", url, *map(str, cmd), "--wait"], timeout=30))
            assert retry == dict(done, preview_url=f"{url}/api/tasks/{done['id']}/preview?original=true")
            restored = json.loads(subprocess.check_output(
                [binary, "--server", url, "wait", recovered["id"]], timeout=30))
            assert restored["output_path"] == recovered["output_path"] and restored["aspect"] == "landscape"
            assert session.get(restored["preview_url"], timeout=10).content == Path(restored["output_path"]).read_bytes()
            latest = json.loads(subprocess.check_output(
                [binary, "--server", url, "wait", recovered["id"], "--latest-render"], timeout=30))
            assert latest["render_id"] == rerendered["render_id"]
            assert session.get(latest["preview_url"], timeout=10).content == Path(rerendered["output_path"]).read_bytes()
            stale = url + f"/api/tasks/{recovered['id']}/preview?render_id={changed['render_id']}"
            assert session.get(stale, timeout=5).status_code == 409
            handoff = folder/"restart.zip"
            subprocess.run([binary, "--server", url, "timeline", "handoff", done["id"], "--output",
                            handoff], check=True, capture_output=True, timeout=20)
            with ZipFile(handoff) as archive:
                assert archive.read("square/subtitles.srt") == (folder / "撤销后.srt").read_bytes()
            assert session.get(url + "/api/tasks/summary", timeout=5).json()["total"] == 4
    print("PASS: CLI/MCP reads, preflight, conflicts, export retries, frozen ZIP/SRT, restart and worker errors")

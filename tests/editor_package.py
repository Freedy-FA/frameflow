"""Move editable cuts into an empty library through the real CLI and MCP."""
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
from threading import Thread
from urllib.parse import urlsplit
from uuid import uuid4
import warnings
from zipfile import ZipFile

from editor_precision import prepare
from editor_smoke import ff, fixtures, server
from episodes import post
from mcp_session import rpc


def make_cuts(root, c, base):
    url, p, image, sound = prepare(root, c, base)
    post(c, url, revision=1, version=dict(action="save", name="私有版本名"))
    post(c, url, revision=2, ops=[
        dict(op="canvas", aspect="square"),
        dict(op="split", clip=1, at=60),
        dict(op="keyframe", clip=1, at=30, camera=dict(x=70, y=30, zoom=175)),
        dict(op="set", clip=2, transition="dissolve", transition_frames=12),
        dict(op="layer", item=dict(start=0, frames=120, content=dict(
            kind="sound", media=sound, volume=30, repeat=True, audio_role="环境声"))),
        dict(op="layer", item=dict(start=0, frames=80, content=dict(
            kind="overlay", media=image, x=100, y=0, width=30))),
        dict(op="layer", item=dict(start=85, frames=30, hidden=True, content=dict(
            kind="overlay", media=image, x=10, y=30, width=20))),
        dict(op="import_srt", srt="1\n00:00:00,000 --> 00:00:02,000\n灯塔\n"),
    ])
    post(c, url + "/reviews", revision=3, review=dict(
        action="add", note=dict(start=8, end=75, text="只留在本机的批注")))
    return url, p, c.get(url).json()


def render(c, url, dest, revision, **args):
    response = c.post(url + "/preview", json=dict(revision=revision, **args), timeout=90)
    assert response.ok, response.text[:250]
    dest.write_bytes(response.content)
    video = ff("-i", dest, "-map", "0:v", "-f", "framehash", "-")
    audio = ff("-i", dest, "-map", "0:a", "-f", "s16le", "-")
    assert len([line for line in video.splitlines() if not line.startswith(b"#")]) == 120
    assert len(audio) > 700000 and any(audio)
    return video, sha256(audio).hexdigest()


def inspect(file, cut, revision, report):
    with ZipFile(file) as z:
        assert z.testzip() is None
        names = z.namelist()
        sources = [n for n in names if n.startswith("sources/")]
        assert sorted(set(names) - set(sources)) == ["manifest.json", "project.json"]
        assert len(names) == len(set(names)) == report["source_count"] + 2
        assert sum(z.getinfo(n).file_size for n in sources) == report["source_bytes"]
        snap = json.loads(z.read("project.json"))
        assert snap["timeline"] == cut["timeline"] and snap["revision"] == revision
        assert set(snap) == {"project_id", "revision", "timeline", "assets"}
        assert snap["project_id"] == cut["id"] and snap["assets"] == cut["assets"]
        manifest = json.loads(z.read("manifest.json"))
        assert manifest["format"] == "frameflow.project.v1"
        assert {f["name"] for f in manifest["files"]} == set(names) - {"manifest.json"}
        for item in manifest["files"]:
            data = z.read(item["name"])
            assert len(data) == item["bytes"] and sha256(data).hexdigest() == item["sha256"]
        for private in ["只留在本机的批注", "私有版本名"]:
            assert private.encode() not in file.read_bytes()
        return {n: z.read(n) for n in names}


def damaged(entries):
    source = next(n for n in entries if n.startswith("sources/task-"))
    # A ZIP appended in place can contain two entries with the same name.
    # A reader that only sees the last entry could verify the wrong file.
    for duplicate in ("project.json", source):
        buf = BytesIO()
        with ZipFile(buf, "w") as z, warnings.catch_warnings():
            warnings.filterwarnings("ignore", "Duplicate name:", UserWarning)
            z.writestr(duplicate, b"earlier copy")
            for entry, body in entries.items():
                z.writestr(entry, body)
        yield buf.getvalue()
    # Re-write valid ZIP CRCs to ensure per-file integrity checks are exercised.
    for name, data in [
        ("manifest.json", None), ("project.json", entries["project.json"] + b" "),
        (source, entries[source][:-1] + bytes([entries[source][-1] ^ 1])),
        ("extra.txt", b"unexpected"), (source, None),
    ]:
        changed = dict(entries)
        if data is None:
            del changed[name]
        else:
            changed[name] = data
        buf = BytesIO()
        with ZipFile(buf, "w") as z:
            for entry, body in changed.items():
                z.writestr(entry, body)
        yield buf.getvalue()


def check_relink_permission(c, base, library):
    # Windows can abort the connection during send() if a local HTTP/1
    # server closes with a large unread body. The caller should see the
    # permission error, without importing or even staging the payload.
    path = "/api/studio/edits/relink"
    payload = bytes(4 * 1024 * 1024)
    for query in ("", "?rights_confirmed=false"):
        response = c.post(base + path + query, data=payload, timeout=8)
        assert response.status_code == 400 and "请确认" in response.json()["error"]
    # A client waiting for permission must not be asked to start the upload.
    url = urlsplit(base)
    with socket.create_connection((url.hostname, url.port), timeout=4) as connection:
        connection.sendall((f"POST {path} HTTP/1.1\r\nHost: {url.netloc}\r\nX-Frameflow: studio\r\n"
                            f"Content-Length: {len(payload)}\r\nExpect: 100-continue\r\n\r\n").encode())
        with connection.makefile("rb") as response:
            assert response.readline().split()[1] == b"400"
    assert not list(library.glob("relink-*"))
    assert not list((library / "materials").iterdir())
    assert c.get(base + "/api/studio/timelines").json() == []


def run(exe, root):
    def cli(*args, error=None):
        result = subprocess.run([exe, "--server", base, "--json-errors", "timeline", *map(str, args)],
                                cwd=root, capture_output=True, timeout=90)
        if error:
            assert result.returncode and json.loads(result.stderr)["code"] == error, result
            return
        assert result.returncode == 0, result.stderr
        return json.loads(result.stdout)

    def mcp(name, error=None, **args):
        response, = rpc(exe, base, [(name, args)], timeout=90)
        data = response["structuredContent"]
        assert response["isError"] == bool(error), data
        if error:
            assert data["code"] == error, data
        return data

    current, saved = root / "当前 剪辑.zip", root / "旧版.zip"
    with server(exe, root, "./original") as (c, base):
        url, old, live = make_cuts(root, c, base)
        pid = old["id"]
        key = dict(id=pid, revision=4)
        raw = root / "original" / "timelines" / (pid + ".json")
        before = raw.read_bytes()
        tasks = (root / "original" / "tasks.json").read_bytes()
        info = cli("pack", pid, 4, "--dry-run")
        plan = mcp("pack_timeline", **key, saved_revision=1, dry_run=True)
        assert info["source_count"] == 3 and info["cut_revision"] == 4
        assert plan["source_count"] == 1 and plan["cut_revision"] == 1
        assert plan["revision"] == 4 and plan["dry_run"] and info["dry_run"]
        assert not list(root.glob("*.zip"))
        for extra in [{}, dict(rights_confirmed=False), dict(dry_run=True, rights_confirmed=True),
                      dict(rights_confirmed=True, saved_revision=None)]:
            mcp("pack_timeline", **key, output=str(current), error="invalid_arguments", **extra)
        cli("pack", pid, 4, "--output", current, error="invalid_arguments")
        cli("pack", pid, 3, "--rights-confirmed", "--output", current, error="conflict")
        cli("pack", pid, 4, "--saved-revision", 2, "--dry-run", error="invalid_request")
        for body, status in [(dict(), 400), (dict(rights_confirmed=True, saved_revision=None), 422),
                             (dict(dry_run=True, ops=[]), 422)]:
            assert c.post(url + "/pack", json=dict(revision=4, **body)).status_code == status
        assert not current.exists()
        result = mcp("pack_timeline", **key, output=str(current), rights_confirmed=True)
        assert result["bytes"] == current.stat().st_size and result["cut_revision"] == 4
        cli("pack", pid, 4, "--output", current, "--rights-confirmed", error="invalid_arguments")
        result = cli("pack", pid, 4, "--saved-revision", 1, "--output", saved, "--rights-confirmed")
        assert result["revision"] == 4 and result["cut_revision"] == 1
        entries = inspect(current, live, 4, info)
        inspect(saved, old, 1, plan)
        assert raw.read_bytes() == before and (root / "original" / "tasks.json").read_bytes() == tasks
        reference = render(c, url, root / "before.mp4", 4)

    # Both clients can check an archive with the sender already shut down.
    base = "http://127.0.0.1:0"
    offline = cli("relink", current, "--dry-run")
    assert offline == mcp("relink_timeline", file=str(current), dry_run=True)
    assert offline["sha256_verified"] and offline["dry_run"] and offline["project_id"] == pid
    assert offline["source_bytes"] == info["source_bytes"] and offline["cut_revision"] == 4
    bad = root / "破损.zip"
    for data in damaged(entries):
        bad.write_bytes(data)
        cli("relink", bad, "--dry-run", error="invalid_arguments")
        mcp("relink_timeline", file=str(bad), dry_run=True, error="invalid_arguments")

    # Even a complete HTTP 200 response can be the wrong cut. The final name
    # must not appear, and rejected downloads must leave no temporary files.
    class Reply(BaseHTTPRequestHandler):
        def do_POST(self):
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            self.send_response(200)
            self.send_header("Content-Type", "application/json" if request.get("dry_run") else "application/zip")
            self.send_header("Content-Length", str(len(self.server.payload)))
            self.end_headers()
            self.wfile.write(self.server.payload)

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Reply) as relay:
        base = f"http://127.0.0.1:{relay.server_port}"
        thread = Thread(target=relay.serve_forever, daemon=True)
        thread.start()
        try:
            files = set(root.iterdir())
            # The source list is used to decide whether to authorize a full
            # media export. A successful response for another cut is unusable.
            for report in [
                plan, dict(info, id=str(uuid4())), dict(info, revision=3),
                dict(info, cut_revision=1), dict(info, saved_revision=1),
                dict(info, dry_run=False), dict(info, sources=info["sources"][:-1]),
                dict(info, source_bytes=info["source_bytes"] + 1),
                dict(info, sources=[], source_count=0, source_bytes=0),
                dict(info, sources=[dict(name="a", bytes=2**64 - 1), dict(name="b", bytes=2)],
                     source_count=2, source_bytes=1),
            ]:
                relay.payload = json.dumps(report).encode()
                cli("pack", pid, 4, "--dry-run", error="invalid_response")
                mcp("pack_timeline", **key, dry_run=True, error="invalid_response")
            relay.payload = json.dumps(info).encode()
            mcp("pack_timeline", **key, saved_revision=1, dry_run=True, error="invalid_response")
            # An extended reply must not forward unrelated private fields.
            relay.payload = json.dumps(dict(info, transcript=["private"],
                                            sources=[dict(f, path="private") for f in info["sources"]])).encode()
            assert cli("pack", pid, 4, "--dry-run") == info
            assert mcp("pack_timeline", **key, dry_run=True) == info
            assert set(root.iterdir()) == files
            for source, expected in [(saved, pid), (current, str(uuid4())), (bad, pid)]:
                relay.payload = source.read_bytes()
                cli("pack", expected, 4, "--output", root / "错误版本.zip",
                    "--rights-confirmed", error="invalid_response")
                assert set(root.iterdir()) == files
        finally:
            relay.shutdown()
            thread.join()

    with server(exe, root, "./received") as (c, base):
        api = base + "/api/studio/"
        timelines = api + "timelines"
        check_relink_permission(c, base, root / "received")
        mcp("relink_timeline", file=str(saved), rights_confirmed=False, error="invalid_arguments")
        cli("relink", current, error="invalid_arguments")
        for data in [current.read_bytes()[:-100], *damaged(entries)]:
            r = c.post(api + "edits/relink?rights_confirmed=true", data=data, timeout=30)
            assert r.status_code == 400, r.text[:300]
            assert not list((root / "received").glob("relink-*"))
        assert c.get(timelines).json() == [] and not list((root / "received/music").glob("*"))
        assert c.get(base + "/api/materials").json()["items"] == []
        one = mcp("relink_timeline", file=str(current), rights_confirmed=True)
        two = cli("relink", saved, "--rights-confirmed")
        assert len({pid, one["id"], two["id"]}) == 3
        for summary, cut in [(one, live), (two, old)]:
            target = timelines + "/" + summary["id"]
            received = c.get(target).json()
            assert summary["revision"] == 1 and summary["pending_reviews"] == 0
            assert summary["aspect"] == cut["timeline"]["aspect"]
            assert not received["versions"] and not received["review_pins"]
            assert not received["undo"] and not received["redo"]
            assert cut["transcript"] == received["transcript"]
            assert not {str(a["media"]) for a in cut["assets"]} & {str(a["media"]) for a in received["assets"]}
            if cut is live:
                assert received["timeline"]["layers"][-1]["hidden"]
                assert render(c, target, root / "after.mp4", 1) == reference
            post(c, target, revision=1, ops=[dict(op="mark", clip=1, at=1, text="继续剪辑")])
        assert raw.read_bytes() == before
    print("PASS: package live/named cuts, source selection, SHA-256, privacy, rollback, 120 decoded frames and PCM")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        fixtures(folder)
        run(Path(sys.argv[1]).resolve(), folder)

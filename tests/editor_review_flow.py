"""Verify review privacy, stale guards and sampled pixels through real CLI/MCP clients."""
import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from uuid import uuid4
from zipfile import ZipFile

from editor_precision import prepare
from editor_smoke import check, ff, fixtures, server
from mcp_session import rpc


def pixels(file, filter_chain=""):
    return ff("-i", file, "-vf", filter_chain + "format=rgb24", "-frames:v", "1",
              "-an", "-f", "rawvideo", "-")


def run(exe, root, c, base):
    url, project, image, _ = prepare(root, c, base)
    pid = project["id"]
    secret = "Private-note-仅供审片"
    env = dict(os.environ, FRAMEFLOW_URL=base)

    def cli(*args, data=None, error=False):
        result = subprocess.run([exe, "--json-errors", "timeline", *map(str, args)], env=env,
                                cwd=root, capture_output=True, timeout=90,
                                input=json.dumps(data).encode() if data is not None else None)
        if error:
            assert result.returncode and not result.stdout, result
            return json.loads(result.stderr)
        assert result.returncode == 0, result.stderr
        return json.loads(result.stdout)

    def mcp(name, revision, error=None, **args):
        value, = rpc(exe, base, [(name, dict(id=pid, revision=revision, **args))], timeout=90)
        assert value["isError"] == bool(error), str(value)[:450]
        data = value["structuredContent"]
        if error:
            assert data["code"] == error, data
        if name == "preview_timeline" and not error:
            assert value["content"][1]["mimeType"] == "image/jpeg" and "jpeg_base64" not in data
            (root / "mcp.jpg").write_bytes(base64.b64decode(value["content"][1]["data"], validate=True))
        return data

    def post(revision, **kwargs):
        return c.post(url + "/reviews", json=dict(revision=revision, **kwargs), timeout=10)

    note = dict(text=secret, start=10, end=51, region=dict(x=250, y=300, width=500, height=500))
    add = dict(action="add", note=note)
    assert post(1, review=add, ops=[]).status_code == 422
    for bad in [dict(start=51), dict(end=121), dict(text=" "), dict(text="x"*501),
                dict(region=dict(x=950, y=0, width=51, height=100)),
                dict(region=dict(x=100, y=0, width=0, height=1))]:
        assert post(1, review=dict(action="add", note=dict(note, **bad))).status_code == 400
    draft = mcp("review_timeline", 1, review=add, dry_run=True)
    assert draft["revision"] == 1 and draft["dry_run"] and draft["pending_reviews"] == 1
    assert draft["item"]["number"] == 1
    assert post(1, review=dict(add, number=45)).status_code == 422
    assert post(1, review=dict(add, note=dict(note, number=45))).status_code == 422
    assert cli("show", pid) == project
    created = cli("review", pid, 1, "-", data=add)
    row = created["item"]
    assert row["number"] == 1 and cli("show", pid)["review_pins"][0]["number"] == 1
    ref = dict(id=row["id"], request_version=row["request_version"])
    assert created["revision"] == 2 and row["sample_frames"] == [10, 30, 50]
    assert c.get(url).json()["timeline"] == project["timeline"]
    assert secret not in c.get(url).text and secret not in json.dumps(cli("show", pid), ensure_ascii=False)
    assert post(1, review=add).status_code == 409
    page = mcp("get_timeline", 2, view="reviews", query="PRIVATE")
    assert page["items"] == [row] and page["pending_reviews"] == 1
    assert cli("show", pid, "--review-id", ref["id"]) == page
    assert cli("show", pid, "--revision", 2, "--review-number", 1) == page
    assert mcp("get_timeline", 2, review_number=1) == page
    assert mcp("get_timeline", 2, review_number=2)["items"] == []
    for invalid in (0, -1, 2**32, "1"):
        mcp("get_timeline", 2, review_number=invalid, error="invalid_arguments")
    for extra in (dict(review_id=ref["id"]), dict(saved_revision=1)):
        mcp("get_timeline", 2, review_number=1, error="invalid_arguments", **extra)
    for invalid in ({"review_number": 0}, {"review_number": 1, "review_id": ref["id"]},
                    {"review_number": 1, "view": "clips"}):
        assert c.get(url, params=invalid).status_code == 400
    for extra in [("--review-id", ref["id"]), ("--saved-revision", "1")]:
        assert cli("show", pid, "--revision", 2, "--review-number", 1, *extra,
                   error=True)["code"] == "invalid_arguments"
    assert mcp("get_timeline", 2, review_id=str(uuid4()))["items"] == []
    mcp("get_timeline", 2, view="clips", review_id=ref["id"], error="invalid_request")
    other = mcp("review_timeline", 2, review=dict(action="add", note=dict(text="Other", start=0, end=1)))
    assert other["item"]["sample_frames"] == [0]
    assert other["item"]["number"] == 2
    assert [r["number"] for r in cli("show", pid, "--view", "reviews")["items"]] == [2, 1]
    assert mcp("get_timeline", 3, review_number=1)["items"] == [row]
    mcp("get_timeline", 2, review_number=1, error="conflict")
    assert mcp("get_timeline", 3, view="reviews", limit=1)["next_offset"] == 1
    assert mcp("get_timeline", 3, review_id=ref["id"])["items"] == [row]
    mcp("preview_timeline", 3, review=ref, sample_frames=[0], error="invalid_request")
    assert cli("preview", pid, 3, "--review-id", ref["id"], "--request-version", 1,
               "--sample-frames", "0", "--output", "bad.jpg", error=True)["code"] == "invalid_arguments"
    assert not (root / "bad.jpg").exists()
    mcp("preview_timeline", 3, review=dict(ref, request_version=2), error="conflict")
    shift = dict(project_id=pid, revision=3, ops=[dict(op="cut_range", start=42, end=47)])
    changed = mcp("get_timeline", 3, review_id=ref["id"], proposal=shift)["items"][0]
    assert changed["stale"] and "clip" not in changed and "sample_frames" not in changed
    assert changed["source_matches"] == [] and "frame_context" not in changed
    mcp("preview_timeline", 3, review=ref, proposal=shift, error="invalid_request")
    repeated = dict(shift, ops=[dict(op="cut_range", start=0, end=5), dict(op="duplicate", clip=1)])
    moved = mcp("get_timeline", 3, review_id=ref["id"], proposal=repeated)["items"][0]
    assert mcp("get_timeline", 3, review_number=1, proposal=repeated)["items"] == [moved]
    assert moved["stale"] and moved["source_matches"] == [
        dict(start=5, end=46), dict(start=120, end=161)], moved
    assert moved["request_version"] == 1 and "frame_context" not in moved
    mcp("preview_timeline", 3, review=ref, proposal=repeated, error="invalid_request")
    assert cli("show", pid, "--review-id", ref["id"])["items"] == [row]
    assert c.get(url).json()["revision"] == 3

    ops = [dict(op="split", clip=1, at=25),
           dict(op="set", clip=2, transition="dissolve", transition_frames=12),
           dict(op="paste_keys", clip=2, at=0, fit=True, keys=[
               dict(at=0, camera=dict(x=50, y=50, zoom=100)),
               dict(at=30, camera=dict(x=100, y=50, zoom=200)),
               dict(at=60, camera=dict(x=0, y=50, zoom=120))]),
           dict(op="layer", item=dict(start=15, frames=60, content=dict(
               kind="overlay", media=image, x=100, y=10, width=24),
               animation=dict(enter="left", enter_frames=20)))]
    proposal = dict(project_id=pid, revision=3, ops=ops)
    preview = mcp("edit_timeline", 3, ops=ops, dry_run=True, summary=True)
    assert preview["dry_run"] and preview["clip_count"] == 2
    sheet = mcp("preview_timeline", 3, review=ref, proposal=proposal)
    assert sheet["sample_frames"] == [10, 30, 50] and sheet["review"] == ref and sheet["region"] == note["region"]
    inspected = mcp("get_timeline", 3, review_id=ref["id"], proposal=proposal)["items"][0]
    context = sheet["frame_context"]
    assert inspected["frame_context"] == context
    assert [(x["frame"], x["clip"], x["at"]) for x in context] == [(10, 1, 10), (30, 2, 5), (50, 2, 25)]
    assert context[1]["transition"] == dict(kind="dissolve", from_clip=1, frames=12)
    assert "transition" not in context[2] and context[2]["camera"]["zoom"] > 140
    assert [x["overlay_layers"] for x in context] == [[], [1], [1]]
    assert "Private-note" not in json.dumps(sheet)
    output = root / "批注.jpg"
    params = ("preview", pid, 3, "--output", output, "--proposal", "-",
              "--review-id", ref["id"], "--request-version", 1)
    saved = cli(*params, data=proposal)
    assert Path(saved.pop("output_path")).samefile(output)
    assert saved.pop("bytes") == output.stat().st_size and saved == sheet
    assert output.read_bytes() == (root / "mcp.jpg").read_bytes()
    cli(*params, data=proposal, error=True)
    assert output.read_bytes() == (root / "mcp.jpg").read_bytes()
    # Full render, ordinary clean sheet and review sheet must agree at the same
    # frames, even across an animated overlay and a crossfade in the second clip.
    movie = root / "preview.mp4"
    cli("preview", pid, 3, "--output", movie, "--proposal", "-", data=proposal)
    check(movie, 120, (640, 360))
    clean_sheet = mcp("preview_timeline", 3, sample_frames=[10, 30, 50], proposal=proposal)
    assert clean_sheet["frame_context"] == context
    clean = pixels(root / "mcp.jpg")
    marked = pixels(output)
    assert len(clean) == len(marked) == 1280*720*3
    for index, at in enumerate([10, 30, 50]):
        tile = pixels(root / "mcp.jpg", f"crop=640:360:{index%2*640}:{index//2*360},")
        full = pixels(movie, f"select=eq(n\\,{at}),")
        assert len(tile) == len(full) == 640*360*3
        mad = sum(abs(a-b) for a, b in zip(tile, full))/len(tile)
        assert mad < 5, (at, mad)
    # The top edge is bright only in the annotated tile, never in normal output.
    def green(buf, x, y):
        return buf[(y*1280+x)*3+1]
    assert green(marked, 240, 108) > green(clean, 240, 108) + 60
    assert abs(green(marked, 880, 108)-green(clean, 880, 108)) < 10
    assert c.get(url).json()["revision"] == 3
    print("CLI and MCP verified against the full preview, including the first-tile outline")

    cut = mcp("edit_timeline", 3, ops=ops)
    assert cut["timeline"]["clips"][1]["keys"][0]["at"] == 47
    assert not mcp("get_timeline", 4, review_id=ref["id"])["items"][0]["stale"]
    progress = mcp("review_timeline", 4, review=dict(ref, action="progress", reply="已复核"))
    assert progress["item"]["request_version"] == 2
    old = dict(**ref, action="resolve", reply="旧回复")
    mcp("review_timeline", 5, review=old, error="conflict")
    assert cli("review", pid, 5, "-", data=old, error=True)["code"] == "conflict"
    mcp("review_timeline", 5, review=dict(old, request_version=2, reply="已核对画面"))
    assert cli("show", pid, "--view", "summary")["pending_reviews"] == 1
    assert cli("undo", pid, 6)["timeline"] == project["timeline"]
    assert cli("redo", pid, 7)["timeline"] == cut["timeline"]
    assert cli("show", pid, "--review-id", ref["id"])["items"][0]["resolved"]
    assert cli("show", pid, "--review-number", 1)["items"][0]["id"] == ref["id"]
    task = cli("export", pid, 8, "--rights-confirmed", "--wait")
    assert task["stage"] == "ready", task
    check(Path(task["output_path"]), 120, (1920, 1080))
    package = root / "handoff.zip"
    cli("handoff", task["id"], "--output", package)
    with ZipFile(package) as zipfile:
        for name in zipfile.namelist():
            if not name.endswith(".mp4"):
                data = zipfile.read(name)
                assert b"Private-note" not in data and ref["id"].encode() not in data, name
        assert json.loads(zipfile.read("landscape/project.json"))["timeline"] == cut["timeline"]
    # A branch is an editable snapshot. Neither unresolved nor completed
    # requests, nor their replies, belong to it.
    original = cli("save-version", pid, 8, "圈选后")
    assert len(original["review_pins"]) == 2
    branch = mcp("branch_timeline", 9, saved_revision=8, title="只带剪法")
    assert branch["pending_reviews"] == 0 and branch["based_on"]["version"] == 8
    copy = cli("show", branch["id"])
    assert copy["timeline"] == dict(cut["timeline"], title="只带剪法")
    assert not copy["review_pins"] and not cli("show", copy["id"], "--view", "reviews")["items"]
    stored = (root / "剪辑 测试" / "timelines" / (copy["id"] + ".json")).read_text(encoding="utf-8")
    assert all(value not in stored for value in [secret, ref["id"], "已核对画面", other["item"]["id"]])
    assert cli("show", pid) == original
    new = cli("review", copy["id"], 1, "-", data=add)
    assert new["item"]["number"] == 1 and new["item"]["id"] != ref["id"]
    assert cli("show", pid) == original
    print("Version conflicts, independent undo, 1080p decode, private handoff and branching passed")


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        fixtures(root)
        with server(exe, root) as (session, origin):
            run(exe, root, session, origin)

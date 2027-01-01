"""Optional real Python MCP client check, using only a temporary local library."""
import asyncio
import json
from pathlib import Path
import sys
import tempfile
from uuid import uuid4
from zipfile import ZipFile

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from editor_smoke import check, fixtures, server


async def exercise(client, root):
    await client.initialize()
    await client.list_tools()

    async def call(name, **args):
        result = await client.call_tool(name, args, read_timeout_seconds=45)
        assert not result.is_error, result.content[0].text
        data = result.structured_content
        assert isinstance(data, dict) and data == json.loads(result.content[0].text)
        return data

    stickman = await call("get_stickman_skill")
    assert "name: directing-stickman-videos" in stickman["markdown"]
    assert "stickman_director" in stickman["markdown"]

    health = await call("health")
    assert Path(health["data_dir_absolute"]).samefile(root / health["data_dir"])
    assert await call("list_tasks") == {"items": []}
    task = await call("import_video", file=str(root / "source.mp4"), rights_confirmed=True)
    project = await call("create_timeline", task=task["id"], original=True)
    ref = dict(id=project["id"], revision=project["revision"])
    draft = await call("suggest_edit", **ref, prompt="第1段在2秒分割", summary=True)
    assert draft["operation_types"] == ["split"] and "ops" not in draft
    review = dict(**ref, proposal_id=draft["proposal_id"])
    clips = await call("get_timeline", **review, view="clips")
    assert clips["dry_run"] and [c["start"] for c in clips["items"]] == [0, 60]
    assert (await call("edit_timeline", **review, dry_run=True, summary=True))["clip_count"] == 2
    cut = await call("edit_timeline", **review, summary=True)
    assert cut["revision"] == ref["revision"] + 1
    ref["revision"] = cut["revision"]

    archive_path = root / "可继续剪辑.zip"
    inventory = await call("pack_timeline", **ref, dry_run=True)
    assert inventory["source_count"] == 1 and not archive_path.exists()
    package = await call("pack_timeline", **ref, output=str(archive_path), rights_confirmed=True)
    checked = await call("relink_timeline", file=str(archive_path), dry_run=True)
    assert checked["sha256_verified"] and checked["bytes"] == package["bytes"]
    assert checked["project_id"] == ref["id"] and checked["cut_revision"] == ref["revision"]
    copy = await call("relink_timeline", file=str(archive_path), rights_confirmed=True)
    assert copy["revision"] == 1 and copy["id"] != ref["id"] and copy["clip_count"] == 2

    sizes = {"square": (1080, 1080), "landscape": (1920, 1080), "vertical": (1080, 1920)}
    jobs = [dict(**ref, aspect=a, request_id=str(uuid4()), rights_confirmed=True, wait_seconds=30)
            for a in sizes]

    async def export(args):
        reply = await client.call_tool("export_timeline", args, read_timeout_seconds=45)
        data = reply.structured_content
        if reply.is_error:
            assert data["code"] == "wait_timeout", data
            data = await call("wait_task", id=data["task_id"], timeout_seconds=30)
        assert data["stage"] == "ready" and data["request_id"] == args["request_id"]
        assert data["aspect"] == args["aspect"]
        return data

    # Match responses by identity even when completion order differs. The
    # gated mcp_session.py fixture checks latency independently of FFmpeg.
    *outputs, _, snapshot = await asyncio.gather(
        *(export(job) for job in jobs), client.send_ping(), call("get_timeline", **ref, view="summary"))
    assert snapshot == cut and len({row["id"] for row in outputs}) == len(jobs)
    assert await asyncio.gather(*(export(job) for job in jobs)) == outputs
    assert (await call("list_tasks", summary=True))["total"] == len(jobs) + 1
    for row in outputs:
        check(row["output_path"], 120, sizes[row["aspect"]])
    # The normal handoff is a small tool result even for three movies. No
    # captions exist in this cut, so requesting an SRT must not create a file.
    output = root / "三画幅交接.zip"
    tasks = [row["id"] for row in outputs]
    saved = await call("save_handoff", tasks=tasks, output=str(output))
    assert saved["bytes"] == output.stat().st_size
    with ZipFile(output) as archive:
        assert archive.testzip() is None
        assert {name.split("/")[0] for name in archive.namelist()} == set(sizes)
        for row in outputs:
            assert archive.read(row["aspect"] + "/video.mp4") == Path(row["output_path"]).read_bytes()
    missing = output.with_suffix(".srt")
    result = await client.call_tool("save_handoff", dict(tasks=tasks[:1], output=str(missing)))
    assert result.is_error and result.structured_content["code"] == "invalid_request"
    assert not missing.exists()
    assert await call("get_timeline", **ref, view="summary") == cut


async def main(binary, root, url):
    mcp = binary.with_name("frameflow-mcp" + binary.suffix)
    params = StdioServerParameters(command=str(mcp), env={"FRAMEFLOW_URL": url})
    async with stdio_client(params) as (reader, writer):
        async with ClientSession(reader, writer) as client:
            await exercise(client, root)


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        fixtures(root)
        with server(exe, root) as (_, url):
            asyncio.run(main(exe, root, url))
    print("PASS: Python MCP SDK, reviewed edit, concurrent exports, retries and three decoded movies")

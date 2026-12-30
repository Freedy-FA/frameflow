"""Exercise revision checks and display rotation through the local service and clients."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from editor_smoke import ff, server


def wait_for_analysis(client, url):
    for _ in range(200):
        result = client.get(url).json()
        if result["stage"] != "analyzing":
            assert result["stage"] == "analyzed", result["last_error"]
            return result
        time.sleep(.1)
    raise TimeoutError("shot analysis")


def prepare(root, client, base):
    source, rotated = root / "source.mp4", root / "rotated.mp4"
    ff("-f", "lavfi", "-i", "color=black:s=320x180:r=30:d=2",
       "-vf", "drawbox=color=white:t=fill:enable='gte(t,1)'", "-c:v", "libx264", source)
    if b"-display_rotation" in ff("-h", "full"):
        ff("-display_rotation", "90", "-i", source, "-c", "copy", rotated)
    else:
        ff("-i", source, "-c", "copy", "-metadata:s:v:0", "rotate=90", rotated)

    def upload(route):
        with rotated.open("rb") as video:
            r = client.post(base + "/api/" + route, files={"file": video},
                            data={"rights_confirmed": "true"})
        r.raise_for_status()
        return r.json()

    task, material = upload("import"), upload("materials")
    url = base + "/api/tasks/" + task["id"]
    # First analysis remains available to clients without a revision.
    client.post(url + "/analyze", json={}).raise_for_status()
    old = wait_for_analysis(client, url)
    for info in (old["analysis"], material):
        assert (info["width"], info["height"]) == (180, 320), info
    assert len(old["analysis"]["shots"]) == 2
    return old, material


def verify(exe, root, client, base):
    old, material = prepare(root, client, base)
    url = base + "/api/tasks/" + old["id"]
    analyze = url + "/analyze"
    project = client.post(base + "/api/studio/timelines", json={"kind": "task", "id": old["id"]})
    project.raise_for_status()
    assert project.json()["timeline"]["aspect"] == "vertical"

    # Window B assigns materials after window A loaded the reference.
    choices = [dict(index=i, keyword="keep", material_id=material["id"]) for i in (1, 2)]
    r = client.post(url + "/shot-plan", json=dict(expected_updated_at=old["updated_at"], choices=choices))
    r.raise_for_status()
    saved = r.json()
    for body in [{}, {"expected_updated_at": old["updated_at"]}]:
        r = client.post(analyze, json=dict(body, min_shot_seconds=1.5))
        assert r.status_code == 409, r.text
        assert client.get(url).json() == saved

    env = dict(os.environ, FRAMEFLOW_URL=base)
    cli = exe.with_name("frameflow" + exe.suffix)
    subprocess.run([cli, "analyze", old["id"], "--expected-updated-at", saved["updated_at"]],
                   env=env, check=True, capture_output=True, timeout=15)
    same = wait_for_analysis(client, url)
    assert same["shot_plan"] == saved["shot_plan"]

    # Only a reviewed, current revision can replace the two shots with one.
    args = dict(id=old["id"], expected_updated_at=same["updated_at"], min_shot_seconds=1.5)
    rpc = dict(jsonrpc="2.0", id=1, method="tools/call", params=dict(name="analyze_video", arguments=args))
    reply = subprocess.check_output([exe.with_name("frameflow-mcp" + exe.suffix)], env=env,
                                    input=(json.dumps(rpc) + "\n").encode(), timeout=15)
    assert not json.loads(reply)["result"]["isError"], reply
    changed = wait_for_analysis(client, url)
    assert len(changed["analysis"]["shots"]) == 1 and not changed.get("shot_plan")
    r = client.post(analyze, json={"expected_updated_at": same["updated_at"]})
    assert r.status_code == 409 and client.get(url).json() == changed
    print("Rotation, stale analysis, CLI plan retention and MCP cut replacement passed.")


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as folder:
        with server(binary, Path(folder)) as (client, base):
            verify(binary, Path(folder), client, base)

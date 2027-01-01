"""Offline integration test for bundled material packs and the static animation assets."""

import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import requests
from editor_smoke import check, ff, server


def exercise(exe, root):
    with server(exe, root) as (c, base):
        api = base + "/api/studio/skills"
        endpoint = api + "/materials"
        library = base + "/api/materials"
        env = dict(os.environ, FRAMEFLOW_URL=base)

        def cli(*args):
            return json.loads(subprocess.check_output([exe, *args], env=env, cwd=root, timeout=30))

        data = Path(cli("health")["data_dir_absolute"]).resolve()
        assert data == (root / "剪辑 测试").resolve()
        entries = cli("skills")
        skill = next(s for s in entries if s.get("material_pack") == "stickman")
        key = {"id": skill["id"], "revision": skill["revision"]}
        assert not skill["updated_at"] and skill["aspect"] == "vertical"
        assert skill["level"] == "timing" and len(skill["markers"]) == 6
        assert c.get(base + "/assets/stickman.jpg").content.startswith(b"\xff\xd8")
        opts = {"pack": "stickman"}
        assert requests.post(endpoint, json=opts).status_code == 403
        assert c.post(endpoint, json=opts, headers={"Origin": "https://example.invalid"}).status_code == 403
        for bad in ({}, {"pack": "../../demo"}, dict(**opts, path="other.mp4")):
            assert 400 <= c.post(endpoint, json=bad).status_code < 500
        assert not c.get(library).json()["items"]
        # A saved copy has its own version and cannot attach a built-in pack.
        custom = {k: skill[k] for k in ("rules", "level", "timing", "aspect", "markers", "material_pack")}
        saved = c.post(api, json=custom)
        saved.raise_for_status()
        assert saved.json()["id"] != key["id"] and "material_pack" not in saved.json()
        assert not c.get(library).json()["items"]

        def install(_):
            with requests.Session() as session:
                session.trust_env = False
                r = session.post(endpoint, json=opts, headers=c.headers, timeout=40)
                r.raise_for_status()
                return r.json()

        with ThreadPoolExecutor(3) as pool:
            results = list(pool.map(install, range(3)))
        pack = results[0]
        assert results[1:] == [pack, pack] and pack["skill"] == key
        items, plan = pack["items"], pack["plan"]
        scenes = plan["scenes"]
        ids = [m["id"] for m in items]
        assert len(set(ids)) == len(items) == len(scenes) == 6
        assert [s["material_id"] for s in scenes] == ids
        assert [s["seconds"] for s in scenes] == skill["timing"]
        assert [m["shot"] for m in skill["markers"]] == list(range(1, 7))
        assert [m["offset_frames"] for m in skill["markers"]] == [18, 26, 16, 29, 85, 24]
        assert len(c.get(library).json()["items"]) == 6
        assert not c.get(base + "/api/studio/timelines").json() and not c.get(base + "/api/tasks").json()
        assert cli("materials", "--query", "火柴人")["total"] == 6

        for i, (item, scene) in enumerate(zip(items, scenes), 1):
            assert scene["line"] and scene["visual"] and scene["keyword"] in item["name"]
            assert item["duration_seconds"] == scene["seconds"] and scene["start"] == 0
            assert f"火柴人 · {i:02}" in item["name"] and item["credit"] and not item["source_url"]
            media = f"{library}/{item['id']}"
            thumb = c.get(media + "/thumb").content
            assert thumb.startswith(b"\xff\xd8")
            if i == 5:
                # Show the finished flower, not the first stroke on an empty page.
                poster = root / "flower.jpg"
                poster.write_bytes(thumb)
                rgb = ff("-i", poster, "-vf", "scale=90:160", "-pix_fmt", "rgb24", "-f", "rawvideo", "-")
                assert (
                    sum(r > 210 and g < 180 and b < 150 for r, g, b in zip(rgb[::3], rgb[1::3], rgb[2::3]))
                    > 400
                ), "flower is missing from thumbnail"
            clip = root / f"{i}.mp4"
            clip.write_bytes(c.get(media + "/preview").content)
            check(clip, int(scene["seconds"] * 30), (1080, 1920), False)
            # Detect accidental substitution by a still or a frozen render.
            frames = ff("-i", clip, "-vf", "fps=5,scale=54:96,format=gray", "-f", "rawvideo", "-")
            size = 54 * 96
            assert len({frames[j : j + size] for j in range(0, len(frames), size)}) >= 6

        compact = cli("skill-materials", "stickman")
        assert compact["plan"] == plan and [m["id"] for m in compact["items"]] == ids
        assert all("signature" not in item for item in compact["items"])
        mcp = exe.with_name("frameflow-mcp" + exe.suffix)
        payload = [
            {
                "jsonrpc": "2.0",
                "id": i,
                "method": "tools/call",
                "params": {"name": "install_skill_materials", "arguments": {"pack": p}},
            }
            for i, p in enumerate(("stickman", "unknown"))
        ]
        out = subprocess.check_output(
            [mcp],
            input=b"".join(json.dumps(r).encode() + b"\n" for r in payload),
            timeout=30,
            cwd=root,
            env=env,
        )
        ok, err = [json.loads(line)["result"] for line in out.splitlines()]
        assert not ok["isError"] and ok["structuredContent"] == compact and err["isError"]

        coast = c.post(api + "/example", json={}).json()
        assert len(coast) == 7 and coast == c.post(endpoint, json={"pack": "coast"}).json()["items"]
        assert coast[0]["id"] == "323759f5-34ae-5a18-872e-5d6fda8d70b1"
        assert len(c.get(library).json()["items"]) == 13
        assert not list((data / "materials").glob("*.part"))

    # Simulate an interrupted install and then a locally modified source.
    last = data / "materials" / ids[-1]
    last.rename(root / "saved-last")
    with server(exe, root) as (c, base):
        endpoint = base + "/api/studio/skills/materials"
        again = c.post(endpoint, json=opts).json()
        assert again["items"][:5] == items[:5] and again["plan"] == plan
        source = last / "source.mp4"
        original = source.read_bytes()
        changed = original[:-1] + bytes([original[-1] ^ 1])
        source.write_bytes(changed)
        err = c.post(endpoint, json=opts)
        assert err.status_code == 400 and "已被修改" in err.json()["error"], err.text
        assert source.read_bytes() == changed

    print("PASS: offline Skill packs, six moving 1080p clips, concurrent reuse, recovery, CLI and MCP")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(sys.argv[1]).resolve(), Path(tmp))

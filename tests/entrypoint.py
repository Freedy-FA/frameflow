"""Check both frameflow launch modes and migration of the data directory setting."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import build_opener, ProxyHandler


def check(exe, root, args, settings, expected):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    url = f"http://127.0.0.1:{port}"
    env = dict(os.environ, FRAMEFLOW_PORT=str(port), FRAMEFLOW_URL=url, RUST_LOG="warn")
    for key in ("FRAMEFLOW_DATA", "VIDEO_WORKBENCH_DATA"):
        env.pop(key, None)
    env.update(settings)
    http = build_opener(ProxyHandler({}))
    process = subprocess.Popen([exe, *args], cwd=root, env=env)
    try:
        for _ in range(100):
            assert process.poll() is None, "frameflow exited before startup"
            try:
                with http.open(url, timeout=2) as response:
                    assert "<title>frameflow " in response.read().decode()
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise TimeoutError(url)
        result = subprocess.check_output([exe, "health"], cwd=root, env=env, timeout=10)
        health = json.loads(result)
        assert health["status"] == "ok" and Path(health["data_dir"]) == Path(expected), health
        assert (root / expected / "media").is_dir()
    finally:
        process.terminate()
        process.wait(timeout=10)


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        assert subprocess.check_output([binary, "--version"], cwd=root, timeout=10).startswith(b"frameflow ")
        help_text = subprocess.check_output([binary, "--help"], cwd=root, timeout=10)
        assert all(command in help_text for command in (b"serve", b"timeline", b"import-audio", b"skill-materials"))
        packs = subprocess.check_output([binary, "skill-materials", "--help"], cwd=root, timeout=10)
        assert b"stickman" in packs and b"coast" in packs
        audio = subprocess.check_output([binary, "import-audio", "--help"], cwd=root, timeout=10)
        assert all(option in audio for option in (b"--kind", b"narration", b"music"))
        assert b"--rights-confirmed" not in audio
        timeline = subprocess.check_output([binary, "timeline", "--help"], cwd=root, timeout=10)
        assert all(command in timeline for command in (b"suggest", b"compare-trials", b"handoff"))
        check(binary, root, [], {}, "data")
        check(binary, root, ["serve"], {"VIDEO_WORKBENCH_DATA": "旧工程"}, "旧工程")
        check(binary, root, [], {"FRAMEFLOW_DATA": "新目录", "VIDEO_WORKBENCH_DATA": "unused"}, "新目录")
        assert not (root / "unused").exists()
    print("frameflow startup, CLI and data directory compatibility passed")

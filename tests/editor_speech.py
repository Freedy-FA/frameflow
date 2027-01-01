"""Optional local test. Pass the server executable, GGML model and a spoken video.

The fixture must contain at least two phrases of Mandarin. Only synthesized
test speech and images are used for the bundled demo; this test never uploads
the supplied file outside its temporary localhost instance.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from playwright.sync_api import sync_playwright

from editor_smoke import server, check
from mcp_session import rpc


def exercise(exe, model, movie, output):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        with server(exe, root) as (c, base):
            timelines = base + "/api/studio/timelines"
            with movie.open("rb") as stream:
                task = c.post(base+"/api/import", data={"rights_confirmed": "true", "title": "海岬的一天 · 口播"},
                              files={"file": stream}).json()
            p = c.post(timelines, json={"kind": "task", "id": task["id"]}).json()
            url = timelines+"/"+p["id"]
            req = {"revision": 1, "language": "zh"}
            missing = c.post(url+"/transcribe", json=req)
            assert missing.status_code == 400 and "whisper.bin" in missing.json()["error"]
            data = root/"剪辑 测试"
            (data/"models").mkdir()
            installed = data/"models"/"whisper.bin"
            try:
                installed.hardlink_to(model)
            except OSError:
                shutil.copyfile(model, installed)
            assert c.post(url+"/transcribe", json=dict(req, revision=2)).status_code == 409
            env = dict(os.environ, FRAMEFLOW_URL=base)
            cli = exe.with_name("frameflow"+exe.suffix)

            def run(*args):
                return json.loads(subprocess.check_output([cli, "timeline", *args], env=env, timeout=120))

            proposal = run("transcribe", p["id"], "1", "--language", "zh")
            lines = proposal["transcript"]
            print("Recognized", lines, flush=True)
            assert len(lines) >= 2 and c.get(url).json() == p
            assert all(0 <= row["start"] < row["end"] <= p["frames"] for row in lines)
            assert proposal["project_id"] == p["id"]
            # Keep the transcript local until the caller requests a page.
            if exe.with_name("frameflow-mcp" + exe.suffix).is_file():
                result, = rpc(exe, base, [
                    ("transcribe_timeline", dict(req, id=p["id"], summary=True))
                ], timeout=120)
                assert not result["isError"], result
                compact = result["structuredContent"]
                assert compact["operation_types"] == ["import_srt"] and compact["proposal_id"]
                assert compact["line_count"] == len(lines) and compact["revision"] == p["revision"]
                assert not {"transcript", "ops", "rounds"}.intersection(compact)
                assert c.get(url).json() == p
                print("MCP transcription summary matches the CLI draft", flush=True)
            srt = root/"识别.SRT"
            srt.write_text(proposal["ops"][0]["srt"], encoding="utf-8-sig")
            assert run("apply", p["id"], "1", str(srt), "--dry-run")["transcript"] == lines
            assert c.get(url).json() == p
            with sync_playwright() as pw:
                browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER", "msedge" if os.name=="nt" else "chromium"))
                page = browser.new_page(viewport={"width": 1520, "height": 980}, locale="zh-CN")
                errors = []
                page.on("pageerror", lambda e: errors.append(str(e)))
                page.set_default_timeout(12000)
                page.goto(base)
                el = page.locator
                def action(key):
                    el(f'#timeline-editor [data-ed="{key}"]').first.click()
                try:
                    el(".st-heading [data-editor]").click()
                    action("open")
                    action("transcript")
                    action("transcribe")
                    action("abort")
                    page.wait_for_function("!document.querySelector('#timeline-editor').hasAttribute('aria-busy')")
                    assert "已取消识别" in el("#ed-message").inner_text()
                    assert c.get(url).json() == p
                    action("transcribe")
                    el(".ed-line-draft").wait_for(timeout=120000)
                    assert el(".ed-line-draft p").count() == len(lines)
                    assert c.get(url).json() == p
                    action("apply-suggestion")
                    el("#ed-lines").wait_for()
                    assert c.get(url).json()["transcript"] == lines
                    el('#ed-lines [data-ed="locate-line"][data-line="2"]').click()
                    assert el("#ed-range").input_value() == str(lines[1]["start"])
                    page.wait_for_function("document.querySelector('#ed-raw video')?.readyState >= 2")
                    if output:
                        output.mkdir(parents=True, exist_ok=True)
                        page.screenshot(path=output/"口播粗剪.png")
                    assert not errors, errors
                finally:
                    browser.close()
            cut = run("suggest", p["id"], "2", "剪掉第2句")
            length = p["frames"] - lines[1]["end"] + lines[1]["start"]
            assert cut["after"] == length
            preview = c.post(url+"/preview", json={"revision": 2, "ops": cut["ops"]}, timeout=120)
            preview.raise_for_status()
            path = root/"剪掉第二句.mp4"
            path.write_bytes(preview.content)
            size = {"vertical": (360,640), "landscape": (640,360), "square": (360,360)}[p["timeline"]["aspect"]]
            check(path, length, size)
            assert c.get(url).json()["revision"] == 2
            if output:
                (output/"识别草稿.srt").write_bytes(c.get(url+"/transcript.srt").content)
                shutil.copyfile(path, output/path.name)
            for _ in range(60):
                if not list((data/"renders").iterdir()):
                    break
                time.sleep(.1)
            assert not list((data/"renders").iterdir())
            print("Local ASR, cancellation, UI, CLI, main-track cut, preview and cleanup passed", flush=True)


if __name__ == "__main__":
    exercise(*(Path(s).resolve() for s in sys.argv[1:4]), Path(sys.argv[4]) if len(sys.argv)>4 else None)

"""Check the director catalog, local planning, CLI round-trip and consent gates."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_smoke import server


def exercise(exe, root):
    with server(exe, root) as (client, base):
        env = dict(os.environ, FRAMEFLOW_URL=base)

        def cli(*args):
            return json.loads(
                subprocess.check_output([str(exe), *args], cwd=root, env=env, timeout=30)
            )

        catalog = cli("director")
        assert catalog["action"] == "catalog" and catalog["version"] == 1
        assert catalog["fps"] == 30 and len(catalog["styles"]) == 25
        assert {row[0][0] for row in catalog["styles"]} == {"A", "B"}
        skill = subprocess.check_output([str(exe), "stickman-skill"], cwd=root, env=env).decode()
        assert "name: directing-stickman-videos" in skill
        assert all(token in skill for token in ("`catalog`", "`plan`", "`prompts`"))
        for key in ("scene", "action", "prop", "camera", "effect"):
            assert catalog["vocabulary"][key]

        request = {
            "action": "plan",
            "input": "script",
            "source": "他把一枚硬币抛向空中。她伸手接住了它。",
            "style": "B2",
            "aspect": "vertical",
            "language": "zh",
            "planner": "local",
            "seconds": 0,
            "model_consent": False,
        }
        path = Path(root) / "director-plan.json"
        path.write_text(json.dumps(request, ensure_ascii=False), encoding="utf-8")
        planned = cli("director", str(path))
        assert planned["action"] == "plan" and planned["board"]["style"] == "B2"
        board = planned["board"]
        assert len(board["shots"]) == 2
        assert "硬币" in "".join(x["line"] for x in board["shots"])
        assert all(30 <= x["frames"] <= 900 for x in board["shots"])

        prompts = client.post(
            base + "/api/studio/director",
            json={"action": "prompts", "board": board},
        )
        prompts.raise_for_status()
        data = prompts.json()
        assert data["action"] == "prompts" and len(data["prompts"]) == 2
        assert all("30 fps" in x["prompt"] for x in data["prompts"])

        a_plan = dict(request, style="A7", source="他把球抛给她。")
        a_path = Path(root) / "director-a.json"
        a_path.write_text(json.dumps(a_plan, ensure_ascii=False), encoding="utf-8")
        a_board = cli("director", str(a_path))["board"]
        assert a_board["style"] == "A7" and a_board["language"] == "zh"

        denied = client.post(
            base + "/api/studio/director",
            json={
                "action": "plan",
                "input": "topic",
                "source": "如何养成好习惯",
                "style": "B1",
                "aspect": "vertical",
                "language": "zh",
                "planner": "model",
                "model_consent": False,
            },
        )
        assert denied.status_code == 400 and "允许" in denied.json()["error"]
        print("PASS: director catalog, 25 styles, CLI plans, prompt export and model consent gate")


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as folder:
        exercise(exe, Path(folder))

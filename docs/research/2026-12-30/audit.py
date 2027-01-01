"""Offline checks for the 2026-12-30 study. Uses only the standard library."""
from argparse import ArgumentParser
from collections import Counter
import csv
import hashlib
import zipfile
from fractions import Fraction
import json
from pathlib import Path
import re

from reviews import PATTERNS
import score

HERE = Path(__file__).resolve().parent


def rows(filename):
    with (HERE / filename).open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def result(name):
    return json.loads((HERE / name).read_text(encoding="utf8"))


def check_reviews():
    data = rows("review-flags.csv")
    key = lambda r: (r["app"], r["id"], r["date"])
    assert len({(r["app"], r["id"]) for r in data}) == len(data) == 1500
    assert Counter(r["app"] for r in data) == {"剪映": 500, "快影": 500, "必剪": 500}
    assert [sum(int(r[k]) for r in data) for k in PATTERNS] == [257,159,55,30,36,35,14,65,42,1]
    assert sum(r["duplicate_text"] == "0" for r in data) == 1472
    assert sum(int(r["stars"]) < 3 and r["cost"] == "1" for r in data) == 178
    assert sum(int(r["stars"]) < 3 for r in data) == 606
    assert [r["id"] for r in data if r["repeat_series"] == "1"] == ["14968998241"]
    coded = rows("topic-coding.csv") + [dict(r, topic="export") for r in rows("export-coding.csv")]
    assert len(coded) == 122 and len({key(r) for r in coded}) == 113
    for topic, counts in {"draft":[9,3,1,1], "subtitles":[13,8,6,5,4],
                          "material":[11,11,9,6,5], "export":[10,9,9,2]}.items():
        subset = [r for r in coded if r["topic"] == topic]
        assert Counter(map(key, subset)) == Counter(key(r) for r in data if r[topic] == "1")
        themes = Counter(r["primary_theme"] for r in subset)
        assert sorted(themes.values(), reverse=True) == counts
        print(topic, dict(themes))


def check_results():
    base = result("observations.json")
    base.pop("tested_build_sha256")
    package, tree, copy = [result("test-" + k + ".json") for k in ("package", "tree", "handoff")]
    assert base == package["baseline"] == tree["baseline"]
    assert base["aspect"]["before"]["scenes"] == base["editor"]["clips"] == 7
    assert base["aspect"]["refresh"]["scenes"] == 0 and base["editor"]["line_kept"]
    assert tree["sha256"] == copy["sha256"] != package["sha256"]
    assert package["arrow_test"] == tree["arrow_test"] and tree["arrow_test"]["correct"] == 0
    for row, start, length in [(package["web"]["default"], 75, 75), (tree["web"]["default"], 45, 45),
                               (tree["web"]["unlinked"], 75, 75), (tree["web"]["locked"], 75, 45)]:
        assert row["line3_frame"] == 45 and row["overlay_frame"] == start
        assert row["spanning_title_frames"] == length and row["undo_exact"] and row["preview_kept_revision"]
        assert row["gold_visible_at_1_7s_and_2_7s"] == [start == 45, start == 75]
    assert copy["task"]["has_audio_stream"] and not copy["storyboard_on"]["has_audio_stream"]
    assert copy["original_unchanged"] and copy["import_to_empty_library"]["status"] == 404
    assert copy["swap_only"]["right_rgb_at_3s"] != copy["storyboard_on"]["right_rgb_at_3s"]
    for key in ("captions","description","tags"):
        assert copy["swap_only"][key] == copy["storyboard_on"][key]
    repeated = result("test-confirmation.json")
    assert repeated["test-tree_same_except_sha256"] and repeated["test-handoff_same_except_sha256"]
    assert repeated["sha256"].startswith("7c2a8e8d0edd")
    named = repeated["named_version_ui"]
    assert all(named[key] for key in ("version_reopened", "original_intact", "new_id",
                                     "clip_1_unchanged", "clip_2_replaced"))
    for key in ("captions", "description", "tags"):
        assert named[key] == copy["swap_only"][key]
    assert named["volumes"] == [0, 0] and named["title"] == "已审 · 第一期"


def check_desktop():
    reviews = rows("desktop-reviews.csv")
    apps = ("1529999940", "424389933", "1631624924", "571213070")
    assert len(reviews) == len({r["id"] for r in reviews}) == 40
    assert not {r["id"] for r in reviews}.intersection(r["id"] for r in rows("review-flags.csv"))
    for app in apps:
        assert [int(r["position"]) for r in reviews if r["app_id"] == app] == list(range(1, 11))
    dates = [r["date"] for r in reviews]
    assert (min(dates), max(dates)) == ("2018-09-14", "2026-12-19")
    assert sum(r["stars"] == "5" for r in reviews) == 20 and all(r["observation"] for r in reviews)
    assert all(r["date"] < "2022" for r in reviews if r["app_id"] == apps[0])
    ff = result("interval-frameflow.json")
    assert ff["sha256"] == result("test-1349.json")["sha256"]
    assert {k: (r["start_seconds"], r["gold_frames"], r["first_gold_frame"])
            for k, r in ff["cases"].items()} == {
        "filename": (0, 0, None), "no_filter": (0, 0, None),
        "manual": (23, 30, 60), "manual_wrong": (12, 0, None)}
    ca = result("interval-clipatlas.json")
    tests = result("clipatlas-tests.json")
    assert ca["revision"] == tests["revision"] and sum(tests["passed"].values()) == 16
    assert tests["failed"] == 0 and len(ca["cases"]) == 9
    for key, lo, hi, overlap in (("file_only", 0, 3, 0), ("time_mark", 23, 26, 1),
                                 ("wrong_mark", 12, 15, 0), ("occupied", 24, 27, 1),
                                 ("too_long", 22, 25, 0)):
        row = ca["cases"][key]
        assert row["action"] == "replaced"
        assert (row["start_ms"], row["end_ms"], row["event_overlap_ms"]) == (
            lo * 1000, hi * 1000, overlap * 1000)
    assert all(ca["cases"][k]["action"] == "unchanged" for k in ("no_fit","rejected","missing_file"))
    assert ca["cases"]["locked"]["action"] == "blocked"


def check_pair(kit):
    record = result("test-pair.json")
    assert re.fullmatch(r"[0-9a-f]{64}", record["kit_sha256"])
    assert record["binary_sha256"] == result("test-1349.json")["sha256"]
    for topic, film, sec in [("X", "C021", 25), ("Y", "C116", 9)]:
        group = record[topic]
        assert group["input_frames"] == 1200 and group["clips"][film] == sec
        for aspect, shape in [("vertical", [360,640]), ("square", [360,360])]:
            assert group["previews"][aspect] == dict(
                size=shape,frames=1050,cues=7,srt_exact=True,
                gold_count=30,gold_start=510,active_blocks=7)

    if kit is None:
        print("SKIP · trial ZIP contents (supply --kit PATH to verify)")
        return
    if hashlib.sha256(kit.read_bytes()).hexdigest() != record["kit_sha256"]:
        raise SystemExit(f"Trial ZIP SHA-256 mismatch: {kit}")
    with zipfile.ZipFile(kit) as z:
        assert z.testzip() is None
        for name in ("pilot.csv", "score.py"):
            # Git checkouts may use CRLF even when the ZIP uses LF.
            assert z.read("主持人/" + name).decode("utf8").replace("\r\n", "\n") == (
                HERE / name).read_text(encoding="utf8")
        for topic in ("X", "Y"):
            assert z.read(topic+"/初稿.srt").decode("utf-8-sig").count("-->") == 8
    print("PASS · trial ZIP SHA-256 and contents")


def check_pilot():
    trial = score.read_rows(HERE / "pilot.csv")
    assert all(not r[k] for r in trial for k in score.COLUMNS[3:])
    assert "等待" in score.score(trial)[-1]
    # Synthetic boundary cases in memory. Never save generated observations.
    for i, r in enumerate(trial[:8]):
        r.update(状态="完成", 基线方法="测试", A主动秒="100", B主动秒="75", A等待秒="5", B等待秒="5",
                 A准备秒="1", B准备秒="2", A合格="1", B合格="1", B严重事件="0", 自主复用=str(int(i < 5)))
    outcome = score.score(trial)
    assert outcome[3:5] == (8, 5) and outcome[5][0] == Fraction(1, 4) and "下一轮" in outcome[-1]
    for col, val, message in [("自主复用","0","未达到"), ("状态","退出","8 对"), ("B合格","0","8 对"),
                              ("B严重事件","1","暂停")]:
        changed = [dict(trial[0], **{col: val}), *trial[1:]]
        assert message in score.score(changed)[-1]
    assert "暂停" in score.score([*trial[:-1], dict(trial[-1], B严重事件="1")])[-1]
    assert "未达到" in score.score([dict(r, B主动秒="76") for r in trial])[-1]
    assert "变慢" in score.score([dict(r, B等待秒="100") for r in trial])[-1]


def check_links():
    for f in HERE.glob("*.md"):
        content = f.read_text(encoding="utf8")
        uses = set(re.findall(r"\]\[([\w-]+)\]", content))
        refs = set(re.findall(r"^\[([\w-]+)\]: https://", content, flags=re.M))
        assert uses == refs, (f, uses ^ refs)
        for url in re.findall(r"\]\(([^)]+)\)", content):
            if not url.startswith("https://"):
                target = (HERE / url.split("#")[0]).resolve()
                assert target.exists() and target.is_relative_to(HERE.parents[2]), (f, url)


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--kit", type=Path, help="also verify the original X/Y trial ZIP")
    args = parser.parse_args()
    if not __debug__:
        parser.error("run without -O so the audit assertions are enabled")
    if args.kit is not None and not args.kit.is_file():
        parser.error(f"trial ZIP not found: {args.kit}")
    check_reviews()
    check_results()
    check_desktop()
    check_pair(args.kit)
    check_pilot()
    check_links()
    print("PASS · 1,500 mobile reviews (113 coded), 40 Mac reviews, both interval probes, four preview records, isolated experiments, pilot boundary cases and local links")

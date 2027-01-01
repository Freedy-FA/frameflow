"""Summarize public CN App Store reviews. Python 3, requests for --refresh.

python reviews.py                            # check saved flags, no network
python reviews.py --refresh new-sample.csv   # a different rolling window
No account, username, review body or title is retained in the exported CSV.
"""
from argparse import ArgumentParser
import csv
from collections import Counter
from datetime import datetime
from pathlib import Path
import re

APPS = {"剪映": 1458072671, "快影": 1195860596, "必剪": 1299589486}
PATTERNS = {
    "cost": "会员|vip|积分|收费|付费|扣费|充值|花钱|氪金|续费|收钱|充钱|买断|掏钱|价格|订阅",
    "ads": "广告|开屏|乱跳转|摇一摇",
    "performance": "卡顿|卡死|闪退|崩溃|死机|卡住|卡退|卡爆|卡到|卡的要死|卡得要死|很卡|太卡|卡成|卡了|发热|发烫|掉帧|延迟|没反应|无响应",
    "export": "导出|导不出|保存失败|无法保存|保存不了|存不了|渲染",
    "subtitles": "字幕|语音识别|识别语音|文字识别|语音转文字|转写",
    "voice": "配音|音色|文本朗读|文字朗读|人声",
    "draft": "草稿|工程文件|存档|闪退后|数据丢失|作品丢|作品没了|项目丢|重装|重新下载",
    "template": "模板|模版|剪同款|套同款",
    "material": "素材|找画面|找镜头|配画面|补画面|空镜",
    "repeat_series": "系列|栏目|下一期|上期|下期|上一期|每期|每一期|复用|批量",
}
FIELDS = ["app", "page", "rank", "id", "date", "stars", "duplicate_text"] + list(PATTERNS)


def encode(raw):
    seen, texts = set(), set()
    for app, page, pos, item in raw:
        identifier = (app, item["id"])
        if identifier in seen:
            continue
        seen.add(identifier)
        text = item["text"]
        key = (app, re.sub(r"\s+", "", text).lower())
        yield dict(app=app, page=page, rank=pos, id=item["id"],
                   date=datetime.fromisoformat(item["date"]).date().isoformat(),
                   stars=item["stars"], duplicate_text=int(key in texts),
                   **{k: int(bool(re.search(v, text, re.I))) for k, v in PATTERNS.items()})
        texts.add(key)


def fetch():
    import requests
    for app, aid in APPS.items():
        for page in range(1, 11):
            url = f"https://itunes.apple.com/cn/rss/customerreviews/page={page}/id={aid}/sortby=mostrecent/json"
            r = requests.get(url, timeout=30)
            r.raise_for_status()
            for i, item in enumerate(r.json()["feed"].get("entry", []), 1):
                if "im:rating" not in item:
                    continue
                yield app, page, i, dict(id=item["id"]["label"], date=item["updated"]["label"],
                    stars=item["im:rating"]["label"], text=item["title"]["label"] + " " + item["content"]["label"])


def write_csv(path, rows):
    rows = list(rows)
    with path.open("x", encoding="utf-8-sig", newline="") as f:
        out = csv.DictWriter(f, fieldnames=FIELDS, lineterminator="\n")
        out.writeheader()
        out.writerows(rows)


def audit(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        data = list(csv.DictReader(f))
    assert len(set((r["app"], r["id"]) for r in data)) == len(data)
    assert all(r[k] in ("0", "1") for r in data for k in [*PATTERNS, "duplicate_text"])
    assert all(1 <= int(r["stars"]) <= 5 and r["app"] in APPS for r in data)
    for app in (*APPS, "合计"):
        all_app = [r for r in data if r["app"] == app or app == "合计"]
        if not all_app:
            continue
        print(app, min(r["date"] for r in all_app), max(r["date"] for r in all_app))
        for name, rows in (("ID", all_app), ("unique_text", [r for r in all_app if r["duplicate_text"] == "0"]),
                           ("1-2 stars", [r for r in all_app if int(r["stars"]) <= 2]),
                           ("Dec 9-27", [r for r in all_app if "2026-12-09" <= r["date"] <= "2026-12-27"])):
            counts = Counter(k for r in rows for k in PATTERNS if r[k] == "1")
            print(name, len(rows), *(f"{k}={counts[k]}" for k in PATTERNS))
        for a, b in (("subtitles", "cost"), ("export", "performance"), ("voice", "cost")):
            print(a, "&", b, sum(r[a] == r[b] == "1" for r in all_app))


if __name__ == "__main__":
    cli = ArgumentParser()
    cli.add_argument("--refresh", type=Path, help="write a new file, never overwrite the snapshot")
    args = cli.parse_args()
    if args.refresh:
        write_csv(args.refresh, encode(fetch()))
    audit(args.refresh or Path(__file__).with_name("review-flags.csv"))

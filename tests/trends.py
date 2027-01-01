"""Offline discovery checks. Use generated snapshots only, never real accounts."""
import json
import os
from datetime import datetime, timedelta, timezone
from pathlib import Path
import subprocess
import sys
import tempfile

from editor_smoke import server


def seed(root):
    directory = root / 'state' / 'trends'
    directory.mkdir(parents=True)
    now = datetime.now(timezone.utc)

    def ago(hours):
        return (now - timedelta(hours=hours)).isoformat()

    titles = {
        "douyin": ("芯片厂发布新一代 GPU", "www.douyin.com/search/gpu"),
        "bili": ("手机新品发布", "search.bilibili.com/all?keyword=phone"),
        "bili_video": ("芯片厂发布新一代 GPU 实测", "www.bilibili.com/video/BV1ab23CD456"),
        "weibo": ("科技 <案例> & 热门", "s.weibo.com/weibo?q=tech"),
        "zhihu": ("怎样看懂财报？", "www.zhihu.com/question/12345"),
        "baidu": ("旅游攻略", "www.baidu.com/s?wd=trip"),
        "toutiao": ("编程课", "www.toutiao.com/trending/910/"),
        "qq": ("航天", "view.inews.qq.com/a/12345"),
        "ithome": ("笔记本测评", "www.ithome.com/0/123/004.htm"),
        "wallstreet": ("银行与利率", "wallstreetcn.com/articles/123"),
        "yicai": ("银行财报解读", "www.yicai.com/video/123.html"),
        "ac": ("夜晚的街道", "www.acfun.cn/v/ac456"),
        "ac_tech": ("电脑硬件评测", "www.acfun.cn/v/ac789"),
        "pear": ("生活小常识", "www.pearvideo.com/video_123"),
    }
    for feed, (title, link) in titles.items():
        item = dict(title=title, url="https://" + link, rank=2)
        if feed == "douyin":
            item["entered_at"] = ago(2)
        if feed == "bili":
            item["entered_at"] = ago(10)
        if feed in ("bili_video", "ac", "ac_tech", "yicai"):
            item.update(published=ago(2), views=65536, author="演示作者")
        if feed == "ac_tech":
            item.update(category="科技制造", delta=3)
        items = [item]
        if feed == "bili_video":
            items.append(dict(title="芯片厂发布新一代 GPU 预告", url="https://www.bilibili.com/video/BV1ab23CD457",
                              views=400000, published=ago(48)))
        if feed == "baidu":
            items.append(dict(title="芯片厂发布新一代 GPU", url="https://www.baidu.com/s?wd=gpu", rank=7))
        board = dict(as_of=ago(0), checked=ago(0), fetched=ago(0), items=items)
        if "entered_at" in item:
            board["compared_with"] = ago(.25)
        (directory / (feed + ".json")).write_text(json.dumps(board, ensure_ascii=False), encoding="utf-8")
    return directory


def check_clients(exe, url, root):
    env = dict(os.environ, FRAMEFLOW_URL=url)
    cli = exe.with_name("frameflow" + exe.suffix)
    mcp = exe.with_name("frameflow-mcp" + exe.suffix)

    def run(args, **kwargs):
        return subprocess.check_output(args, env=env, cwd=root, timeout=20, **kwargs)

    sources = json.loads(run([cli, "trend-sources"]))
    assert len(sources["feeds"]) == 15
    assert {"links", "public"}.issubset(sources["douyin_video_sources"])
    bad = subprocess.run([cli, 'search-douyin', '--url', 'https://example.com/video/1234567891111'],
                         cwd=root, env=env, capture_output=True, timeout=5)
    assert bad.returncode and '单条作品' in bad.stderr.decode()
    cached = json.loads(run([cli, "trends", "--platform", "抖音", "--kind", "video", "--offline"]))
    assert len(cached) == 1 and cached[0]["id"] == "douyin_video"
    hits = json.loads(run([cli, "trends", "--platform", "B站", "--platform", "AcFun",
                           "--topic", "科技", "--kind", "video", "--hours", "24", "--offline"]))
    assert [len(b["items"]) for b in hits] == [1, 0, 1]
    fresh = json.loads(run([cli, "trends", "--entered-hours", "3", "--offline"]))
    assert [b["platform"] for b in fresh if b["items"]] == ["抖音"]
    calls = [("list_trend_sources", {}), ("discover_trends", dict(topic="财经", offline=True, kind="video")),
             ("discover_trends", dict(platforms=["未接入"], offline=True)),
             ("discover_trends", dict(entered_hours=24, offline=True)),
             ("search_douyin_videos", dict(keyword="VibeMotion", days=31)),
             ("search_douyin_videos", dict(urls=["https://www.douyin.com/search/test"]))]
    messages = [json.dumps(dict(jsonrpc="2.0", id=i, method="tools/call",
                               params=dict(name=name, arguments=args))) for i, (name, args) in enumerate(calls)]
    rows = [json.loads(line)["result"] for line in run([mcp], input=("\n".join(messages) + "\n").encode()).splitlines()]
    assert [r["isError"] for r in rows] == [False, False, True, False, True, True]
    assert rows[0]["structuredContent"] == sources
    assert [b["platform"] for b in rows[1]["structuredContent"] if b["items"]] == ["第一财经"]
    assert [b["platform"] for b in rows[3]["structuredContent"] if b["items"]] == ["抖音", "B站"]
    print("PASS: CLI, MCP catalog and multiselect, domain and kind filters")


def check(exe, root):
    directory = seed(root)
    with server(exe, root, "./state") as (client, url):
        path = url + "/api/studio/trends"
        assert client.get(path, headers={"X-Frameflow": None}).status_code == 403
        catalog = client.get(path).json()
        assert len({b["platform"] for b in catalog["feeds"]}) == 12
        assert {"科技", "财经"}.issubset(catalog["topics"])
        assert all(set(b) == {"id", "name", "platform", "video"} for b in catalog["feeds"])
        for data in ({"offline": True, "refresh": True}, {"platforms": ["未知"]}, {"hours": 169}, {"entered_hours": 25},
                     {"limit": 1001}, {"url": "https://example.org/"}, {"exclude": "词" * 201}):
            assert 400 <= client.post(path, json=data).status_code < 500
        assert not client.post(path + "/douyin", json={"keyword": "", "days": 0}).ok

        def offline(**data):
            result = client.post(path, json=dict(offline=True, **data), timeout=5)
            result.raise_for_status()
            return result.json()

        boards = offline()
        assert len(boards) == 15 and all(b["cached"] and not b["error"] for b in boards)
        assert sum(bool(b["items"]) for b in boards) == 14
        assert not offline(platforms=["抖音"], kind="video")[0]["items"]
        lookup = path + "/douyin/videos"
        assert client.post(lookup, json={}, headers={"X-Frameflow": None}).status_code == 403
        for data in ({}, {"source":"links"}, {"keyword":"test", "limit":0},
                     {"keyword":"test", "source":"official", "days":30},
                     {"keyword":"test", "urls":["https://localhost/video/7421123456789012345"]},
                     {"keyword":"test", "source":"public", "urls":["https://example.org"]},
                     {"keyword":"test", "sort":"other"}, {"urls":["https://www.douyin.com/video/123456789012"] * 13}):
            assert client.post(lookup, json=data, timeout=3).status_code == 400, data
        assert not offline(platforms=["抖音"], hours=24)[0]["items"]
        assert not offline(platforms=["抖音"], entered_hours=1)[0]["items"]
        hit = offline(platforms=["抖音"], entered_hours=3)[0]["items"][0]
        assert hit["entered_at"] and hit["published"] is None
        assert not offline(platforms=["抖音"], entered_hours=3, hours=24)[0]["items"]
        tech = offline(feeds=["bili_video"], topic="科技", keyword="gpu，电脑", exclude="预告")
        assert len(tech[0]["items"]) == 1
        assert len(offline(feeds=["bili_video"])[0]["items"]) == 2
        assert offline(feeds=["ac_tech"], keyword="演示作者")[0]["items"][0]["delta"] == 3
        assert offline(feeds=["ac_tech"], keyword="科技制造")[0]["items"]
        check_clients(exe, url, root)
        dy = directory / "douyin_video.json"
        past = lambda h: (datetime.now(timezone.utc) - timedelta(hours=h)).isoformat()
        items = [dict(title="Vibe-Motion", published=past(2), verified_at=past(age), likes=n,
                      url="https://www.douyin.com/video/747123456789012345" + str(i))
                 for i, (age, n) in enumerate([(2, 17), (0, 180), (25, 99), (-1, 100)])]
        items.append(dict(items[0], url="https://www.douyin.com/search/gpu"))
        dy.write_text(json.dumps(dict(items=items)), encoding="utf8")
        board = offline(platforms=["抖音"], kind="video", keyword="vibemotion", hours=24)[0]
        assert [v["likes"] for v in board["items"]] == [180,17] and board["stale"]
        assert not offline(feeds=["douyin_video"], entered_hours=24)[0]["items"]
        assert not offline(feeds=["douyin_video"], hours=1)[0]["items"]
        assert not offline(feeds=["douyin_video"], exclude="motion")[0]["items"]
        dy.write_text("broken", encoding="utf8")
        assert offline(feeds=["douyin_video"])[0]["error"] and dy.read_text() == "broken"
        cache = directory / "bili_video.json"
        board = json.loads(cache.read_text(encoding="utf-8"))

        def cached(**changes):
            cache.write_text(json.dumps(dict(board, **changes)), encoding="utf-8")
            return offline(feeds=["bili_video"])[0]

        old = cached(fetched=past(1), as_of=past(1), error="暂时离线")
        assert old["stale"] and old["items"] and old["error"] == "暂时离线"
        assert not cached(fetched=past(25), as_of=past(25))["items"]
        assert not cached(archived=True, as_of=past(37))["items"]
        cache.write_text("incomplete", encoding="utf-8")
        boards = offline(feeds=["bili_video", "yicai"])
        assert boards[0]["error"] and not boards[0]["items"] and boards[1]["items"]
        assert not client.get(url + "/api/tasks").json()
        print("PASS: 14 boards and verified Douyin works, local-only access, no date substitution, stale/expired and damaged caches")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(), Path(tmp))

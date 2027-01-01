"""Desktop and mobile discovery, then a real local study and render without publishing."""
from pathlib import Path
from datetime import datetime, timedelta, timezone
import json
import os
import sys
import tempfile

from playwright.sync_api import sync_playwright
from editor_smoke import ff, server
from trends import seed


def check_updates(browser, client, url):
    """Advance a test clock without waiting for real websites or changing system time."""
    path = url + "/api/studio/trends"
    boards = {b["id"]: b for b in client.post(path, json={"offline": True}).json()}
    page = browser.new_page()
    page.set_default_timeout(7000)
    start = datetime.now(timezone.utc)
    page.clock.install(time=start)
    polls, pending = [], []

    def work(index, title, minutes):
        return dict(title=title, topics=["科技"], url=f"https://www.douyin.com/video/747123456789012345{index}",
                    verified_at=(start + timedelta(minutes=minutes)).isoformat())

    first = work(1, "即将过期的作品", -1439)
    cached = work(2, "缓存命中", -1434)
    fresh = work(3, "刚核验的作品", 4)
    boards["douyin_video"].update(items=[first, cached], checked=start.isoformat())

    def respond(route):
        req = route.request
        if req.method == "GET":
            return route.continue_()
        feed, = req.post_data_json["feeds"]
        board = boards[feed]
        polls.append(feed)
        if feed == "douyin_video" and req.post_data_json["refresh"]:
            pending.append(route)
            return
        if len(polls) > len(boards) and board["items"]:
            board["checked"] = (start + timedelta(minutes=15)).isoformat()
            board["items"][0]["title"] = "自动更新后的新选题"
        route.fulfill(json=[board])

    page.route(path, respond)
    lookup = dict(items=[fresh, cached], as_of=fresh["verified_at"], checked=1, cached_count=1, matched=2, failed=0)
    page.route(path + "/douyin/videos", lambda route: route.fulfill(json=lookup))
    try:
        page.goto(url + "/#trends")
        page.locator("#tr-current").filter(has_text="15/15").wait_for()
        page.locator('[data-tr="platform"][data-value="抖音"]').click()
        page.locator('#tr-kinds [data-value="video"]').click()
        page.locator("#tr-auto").uncheck()
        rows = page.locator("#tr-list .tr-row")
        rows.filter(has_text=first["title"]).locator(".tr-fav").click()
        page.clock.fast_forward(4 * 60_000)
        assert rows.locator("strong").all_text_contents() == [cached["title"]]
        page.locator(".tr-tools [data-tr=lookup]").click()
        page.locator("#tr-dy-query").fill("作品")
        page.locator("#tr-dy-form [type=submit]").click()
        page.locator("#tr-dy-results article").first.wait_for()
        page.locator("[data-tr=quit-search]").click()
        assert sorted(rows.locator("strong").all_text_contents()) == sorted([fresh["title"], cached["title"]])
        page.clock.fast_forward(3 * 60_000)
        assert rows.locator("strong").all_text_contents() == [fresh["title"]]
        page.locator("#tr-saved").click()
        assert rows.locator("strong").all_text_contents() == [first["title"]]
        page.locator("#tr-saved").click()
        page.locator('#tr-kinds [data-value=""]').click()
        page.locator("#tr-auto").check()
        # Search did not reset the original 15-minute board refresh deadline.
        page.clock.fast_forward(7 * 60_000)
        assert sorted(polls) == sorted(boards)
        print("PASS: individual verification expiry with auto off, mixed search results and retained favorites")
        page.clock.fast_forward(65_000)
        page.locator("#tr-list").filter(has_text="自动更新后的新选题").wait_for()
        assert sorted(polls[15:]) == ["douyin", "douyin_video"]
        page.locator("#tr-auto").uncheck()
        page.clock.fast_forward(16 * 60_000)
        assert sorted(polls[15:]) == ["douyin", "douyin_video"]
        # A board read that started before the lookup may finish afterwards.
        # Keep both new works and newer measurements of existing ones.
        with page.expect_request(lambda r: r.url == path and r.post_data_json["feeds"] == ["douyin_video"]):
            page.locator("#tr-refresh").click()
        page.locator("#tr-current").filter(has_text="1 个更新中").wait_for()
        page.locator('#tr-kinds [data-value="video"]').click()
        updated = work(3, "重新核验的作品", 31)
        added = work(4, "并发搜索的新作品", 31)
        lookup.update(items=[updated, added], as_of=updated["verified_at"], checked=2, cached_count=0)
        page.locator(".tr-tools [data-tr=lookup]").click()
        page.locator("#tr-dy-query").fill("作品")
        page.locator("#tr-dy-form [type=submit]").click()
        page.locator("#tr-dy-results article").first.wait_for()
        page.locator("[data-tr=quit-search]").click()
        other = work(5, "另一个窗口查到的作品", 30)
        pending.pop().fulfill(json=[dict(boards["douyin_video"], items=[fresh, other, first],
                                         checked=(start + timedelta(minutes=31)).isoformat())])
        page.locator("#tr-current").filter(has_text="更新中").wait_for(state="hidden")
        actual = rows.locator("strong").all_text_contents()
        assert sorted(actual) == sorted([updated["title"], added["title"], other["title"]]), actual
        assert sorted(polls[17:]) == ["douyin", "douyin_video"]
        print("PASS: delayed board read preserves concurrent lookups and newer verification times")
        page.locator("#tr-auto").check()
        page.locator('#trends a[href="#workspace"]').click()
        page.locator("#trends").wait_for(state="hidden")
        page.clock.fast_forward(16 * 60_000)
        assert sorted(polls[17:]) == ["douyin", "douyin_video"]
        print("PASS: timed refresh only polls selected platforms, stops when off or in workspace")
    finally:
        page.close()


def check_cache_age(browser, client, url):
    """A loaded board can age out while the user keeps the editor open."""
    path = url + "/api/studio/trends"
    boards = {b["id"]: b for b in client.post(path, json={"offline": True}).json()}
    page = browser.new_page(viewport={"width": 1440, "height": 940})
    page.set_default_timeout(7000)
    now = datetime.now(timezone.utc)
    page.clock.install(time=now)

    def ago(minutes):
        return (now - timedelta(minutes=minutes)).isoformat()

    boards["bili_video"].update(archived=True, as_of=ago(36 * 60 - 1))
    boards["ac"].update(as_of=ago(24 * 60 - 2), fetched=ago(24 * 60 - 2), stale=True)
    boards["pear"].update(as_of=ago(12), fetched=ago(12))
    boards["pear"]["items"][0].update(published=ago(24 * 60 - 5), entered_at=ago(3 * 60 - 7))
    polls = []

    def respond(route):
        if route.request.method == "GET":
            return route.continue_()
        feed, = route.request.post_data_json["feeds"]
        polls.append(feed)
        route.fulfill(json=[boards[feed]])

    page.route(path, respond)
    at = page.locator
    try:
        page.goto(url + "/#trends")
        at("#tr-current").filter(has_text="15/15").wait_for()
        at("#tr-auto").uncheck()
        rows = at("#tr-list .tr-row")
        archived = rows.filter(has_text="新一代 GPU 实测")
        old = rows.filter(has_text="夜晚的街道")
        fresh = rows.filter(has_text="生活小常识")
        archived.locator(".tr-fav").click()
        archived.locator(".tr-select").click()
        at("#tr-title").fill("保留正在编辑的选题")
        assert old.count() == 1 and not fresh.locator("em").count()
        page.clock.fast_forward(90_000)
        assert not archived.count() and old.count() == 1
        assert at(".tr-detached").is_visible() and at("#tr-title").input_value() == "保留正在编辑的选题"
        page.clock.fast_forward(120_000)
        assert not old.count() and fresh.locator("em").inner_text() == "旧缓存"
        assert "13/15" in at("#tr-current").inner_text()
        at("#tr-saved").click()
        assert archived.count() == 1 and sorted(polls) == sorted(boards)
        at("#tr-saved").click()
        for option in ("24", "new3"):
            at("#tr-hours").select_option(option)
            assert fresh.count() == 1
            page.clock.fast_forward(120_000)
            assert not fresh.count()
        at("#tr-hours").select_option("0")
        assert fresh.count() == 1 and sorted(polls) == sorted(boards)
        print("PASS: 24-hour cache and 36-hour archive expiry without polling or losing an edit or favorite")
    finally:
        page.close()


def video_search(browser, client, url, output):
    """No live lookup or external player during UI tests."""
    page = browser.new_page(viewport={"width": 1366, "height": 900})
    page.set_default_timeout(8000)
    errors, queries, players = [], [], []
    page.on("pageerror", lambda e: errors.append(str(e)))
    now = datetime.now(timezone.utc).isoformat()
    work = "https://www.douyin.com/video/7471234567890123456"
    item = dict(title="Vibe-Motion <示例>", author="作者", likes=345, seconds=42,
                published=now, verified_at=now, topics=["科技"], url=work)

    def handle(route):
        req = route.request
        if req.url == url + "/api/studio/trends/douyin/videos":
            queries.append(req.post_data_json)
            if req.post_data_json.get("keyword") == "限流":
                return route.fulfill(status=400, json={"error":"公开检索额度暂时用完"})
            return route.fulfill(json=dict(items=[item, dict(item, url="https://www.douyin.com/search/123")],
                                           checked=2, matched=1, failed=1, as_of=now, cached_count=0))
        if req.url == "https://open.douyin.com/player/video?vid=7471234567890123456&autoplay=0":
            players.append(req.url)
            return route.fulfill(content_type="text/html", body="test player")
        if not req.url.startswith(url + "/") or req.url.endswith(("/resolve","/dispatch")):
            errors.append(req.url)
            return route.abort()
        route.continue_()

    page.route("**/*", handle)
    at = page.locator
    try:
        page.goto(url + "/#trends")
        at("#tr-current").filter(has_text="15/15").wait_for()
        at("#tr-keyword").fill("VibeMotion")
        assert not queries and not players
        at(".tr-tools [data-tr=lookup]").click()
        assert at("#tr-dy-query").input_value() == "VibeMotion"
        at("#tr-dy-source").select_option("public")
        at("#tr-dy-days").select_option("30")
        at("#tr-dy-sort").select_option("latest")
        at("#tr-dy-form [type=submit]").click()
        at("#tr-dy-status").filter(has_text="1 条无法核验").wait_for()
        assert queries == [dict(source="public", keyword="VibeMotion", days=30, sort="latest")]
        assert at("#tr-dy-results article").count() == 1
        assert "赞 345" in at("#tr-dy-results").inner_text() and not players
        assert "<示例>" in at("#tr-dy-results").inner_text()
        for width in [1366, 360]:
            page.set_viewport_size({"width":width, "height":810})
            assert at("#tr-dy-dialog").evaluate("el=>el.scrollWidth<=el.clientWidth+1")
            if output:
                page.screenshot(path=output / f"video-search-{width}.png")
        at("#tr-dy-results [data-tr=preview]").click()
        at("#tr-player iframe").wait_for()
        assert len(players) == 1
        at("[data-tr=quit-player]").click()
        at("#tr-player iframe").wait_for(state="detached")
        at("#tr-dy-results [data-tr=use-work]").click()
        at("#tr-mobile[open]").wait_for()
        assert at("#tr-links").input_value() == work and not at("#tr-rights").is_checked()
        at("#tr-links").fill("")
        at("#tr-rights").check()
        at("[data-tr=same-topic]").click()
        at("#tr-dy-source").select_option("links")
        at("#tr-dy-links").fill(work + "\n" + work)
        at("#tr-dy-form [type=submit]").click()
        at("#tr-dy-results [data-tr=use-work]").click()
        assert queries[-1] == dict(source="links", urls=[work], days=7, sort="latest")
        at("[data-tr=quit-search]").click()
        assert at("#tr-links").input_value() == work and not at("#tr-rights").is_checked()
        at("#tr-mobile [data-tr=close]").click()
        at(".tr-tools [data-tr=lookup]").click()
        at("#tr-dy-source").select_option("public")
        at("#tr-dy-query").fill("限流")
        at("#tr-dy-query").press("Enter")
        at("#tr-dy-status").filter(has_text="额度").wait_for()
        assert at("#tr-dy-results article").count() == 0
        assert not errors and not client.get(url + "/api/tasks").json(), errors
        print("PASS: Douyin search, source selection, inline player, mobile selection, consent reset and rate limit")
    finally:
        page.close()


def exercise(browser, root, client, url, output):
    page = browser.new_page(viewport={"width": 1440, "height": 940})
    page.set_default_timeout(12000)
    errors, requests = [], []
    page.on("pageerror", lambda e: errors.append(str(e)))

    def restrict(route):
        path = route.request.url
        if not path.startswith(url + "/") or path.endswith(("/dispatch", "/resolve", "/plan", "/style")):
            errors.append(path)
            route.abort()
        else:
            if path.endswith("/studio/trends") and route.request.method == "POST":
                requests.append(route.request.post_data_json)
            route.continue_()

    page.route("**/*", restrict)
    at = page.locator

    def click(action, value=None):
        extra = "" if value is None else f'[data-value="{value}"]'
        at(f'#trends [data-tr="{action}"]{extra}').first.click()

    def ready():
        page.wait_for_function("!document.querySelector('#st-body').inert")
        assert not errors, errors

    def capture(name, width):
        page.set_viewport_size({"width": width, "height": 900})
        assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth + 1"), name
        if output:
            page.screenshot(path=output / f"{name}-{width}.png")

    def loaded():
        at("#tr-current").filter(has_text="15/15").wait_for()
        assert not errors, errors

    try:
        page.goto(url)
        at("#st-body [data-bind=links]").wait_for()
        assert not requests
        at(".trend-entry").click()
        loaded()
        assert at("#tr-list .tr-row").count() == 15
        assert len(requests) == 15
        assert "科技 <案例> & 热门" in at("#tr-list").inner_text()
        at("#tr-sort").select_option("shared")
        assert "2 平台" in at(".tr-row").first.inner_text()
        assert "百度 #7" in at(".tr-peers").inner_text()
        assert at("#tr-related a").count() >= 1
        at("#tr-hours").select_option("new3")
        assert at(".tr-row").count() == 1 and "抖音" in at(".tr-row").inner_text()
        assert at(".tr-new").first.inner_text() == "新入榜"
        assert "发现入榜" in at(".tr-source").inner_text()
        at("#tr-hours").select_option("new24")
        assert at(".tr-row").count() == 2
        page.reload()
        loaded()
        assert at("#tr-hours").input_value() == "new24" and at(".tr-row").count() == 2
        at("#tr-hours").select_option("0")
        click("domain", "科技")
        click("platform", "B站")
        click("platform", "AcFun")
        click("kind", "video")
        assert at(".tr-row").count() == 3
        at("#tr-hours").select_option("24")
        assert at(".tr-row").count() == 2
        at("#tr-keyword").fill("演示作者")
        at("#tr-exclude").fill("GPU")
        assert at(".tr-row").count() == 1 and "AcFun" in at(".tr-row").inner_text()
        assert "↑3" in at(".tr-row").inner_text()
        at("#tr-list .tr-fav").first.click()
        at("#tr-auto").uncheck()
        click("channel")
        at("#tr-channel input").fill("数码早报")
        at("#tr-channel button[type=submit]").click()
        requests.clear()
        page.reload()
        at("#tr-current").filter(has_text="4/4").wait_for()
        assert all(r["feeds"][0] in ("ac", "ac_tech", "bili", "bili_video") for r in requests)
        assert not at("#tr-auto").is_checked()
        assert "已收藏 1" in at("#tr-saved").inner_text()
        at("#tr-saved").click()
        assert "AcFun" in at(".tr-row").inner_text()
        at("#tr-saved").click()
        click("reset")
        loaded()
        at("#tr-channels").select_option("数码早报")
        assert at("#tr-keyword").input_value() == "演示作者"
        assert at("#tr-hours").input_value() == "24" and at(".tr-row").count() == 1
        assert at("#tr-exclude").input_value() == "GPU"
        assert not at("#tr-auto").is_checked()
        click("reset")
        click("domain", "财经")
        click("kind", "video")
        assert at(".tr-row").count() == 1 and "第一财经" in at(".tr-row").inner_text()
        assert "不确定性" in at("#tr-angle").input_value()
        for width in (1366, 1080, 768, 390, 360):
            capture("finance", width)
        click("pick")
        at("#tr-mobile[open]").wait_for()
        assert at("#tr-mobile").evaluate("el=>el.scrollWidth<=el.clientWidth+1")
        at("#tr-title").fill("这份财报里有什么")
        at("#tr-angle").fill("先核对财报日期")
        capture("detail", 390)
        click("episode")
        assert at("#ep-title").input_value() == "这份财报里有什么"
        at("#ep-close").click()
        capture("desktop", 1440)
        click("create")
        assert at("#st-body [data-bind=topic]").input_value() == "这份财报里有什么"
        assert at("[data-bind=notes]").input_value() == "先核对财报日期"
        assert "第一财经" in at("#st-body .trend-credit").inner_text()
        at("#st-body [data-st=quick]").click()
        ready()
        at("#draft-state").filter(has_text="已保存").wait_for()
        draft = client.get(url + "/api/studio/drafts").json()[0]
        path = url + "/api/studio/drafts/" + draft["id"]
        assert client.get(path).json()["data"]["trend"]["url"].endswith("/video/123.html")
        print("PASS: 14 boards, domain/platform/date, favorites, mobile, episode and storyboard with credit")

        at("#st-body a[href='#trends']").click()
        click("reset")
        click("platform", "抖音")
        click("kind", "video")
        assert "话题榜" in at("#tr-list").inner_text()
        at("#tr-list [data-tr=kind]").click()
        click("find")
        at("#tr-links").fill("https://www.douyin.com/search/芯片")
        click("reference")
        assert "单条作品" in at(".tr-message").inner_text()
        at("#tr-links").fill("分享 https://www.douyin.com/video/7471234567890123456?from=copy")
        page.once("dialog", lambda d: d.dismiss())
        click("reference")
        assert at("#trends").is_visible()
        assert at("#st-body [data-bind=title]").input_value() == "这份财报里有什么"
        page.once("dialog", lambda d: d.accept())
        click("reference")
        assert at("#st-body [data-bind=links]").input_value() == "https://www.douyin.com/video/7471234567890123456"
        assert not at("[data-bind=rights]").is_checked()
        assert client.get(path).json()["data"]["notes"] == "先核对财报日期"
        assert not client.get(url + "/api/tasks").json()
        at("#st-body a[href='#trends']").click()
        click("reset")
        click("platform", "AcFun")
        click("domain", "科技")
        click("find")
        at("#tr-title").fill("芯片的工作原理")
        at("#tr-files").set_input_files(root / "reference.mp4")
        # The next successful refresh drops this item. Its editor and its
        # user-selected file must survive, without transferring to another URL.
        cache = root / "state" / "trends" / "ac_tech.json"
        fresh = json.loads(cache.read_text(encoding="utf-8"))
        fresh["items"][0].update(title="新一代芯片发布", url="https://www.acfun.cn/v/ac999")
        cache.write_text(json.dumps(fresh), encoding="utf-8")
        at("#tr-refresh").click()
        at(".tr-detached").wait_for()
        assert "新一代芯片发布" in at("#tr-list").inner_text()
        assert at("#tr-title").input_value() == "芯片的工作原理"
        assert at("#tr-files").input_value().endswith("reference.mp4")
        print("PASS: new entry windows and retained editor after a board refresh")
        click("measure")
        assert "确认" in at(".tr-message").inner_text()
        assert not client.get(url + "/api/tasks").json()
        at("#tr-rights").check()
        page.once("dialog", lambda d: d.accept())
        click("measure")
        dialog = at("#st-rule-editor")
        dialog.wait_for(timeout=45000)
        ready()
        assert not at("[data-bind=rights]").is_checked()
        assert at("#st-timing").input_value()
        dialog.locator("[name=name]").fill("三段讲解")
        dialog.locator("[type=submit]").click()
        at(".sk-sheet").wait_for()
        assert at("[data-bind=topic]").input_value() == "芯片的工作原理"
        at("#st-body [data-st=quick]").click()
        ready()
        at("[data-bind=uploadRights]").check()
        at("[data-upload=batch]").set_input_files(root / "replacement.mp4")
        at("[data-scene=start]").first.wait_for()
        ready()
        at("#st-final-rights").check()
        at("[data-st=produce]").click()
        at(".st-finish video").wait_for(timeout=60000)
        ready()
        task = next(t for t in client.get(url + "/api/tasks").json() if t.get("production"))
        assert task["stage"] == "ready" and not task.get("deliveries")
        assert task["production"]["local_only"] and task["production"]["trend"]["platform"] == "AcFun"
        assert task["production"]["trend"]["url"].endswith("/v/ac789")
        assert task["title"] == "芯片的工作原理"
        ff("-xerror", "-i", root / task["file_path"], "-f", "null", "-")
        at("#st-body [data-st=send]").click()
        assert at("#st-send [data-mode]").input_value() == "assist"
        assert not at("#st-send [data-approve]").is_checked()
        assert task["title"] in at("#st-send").inner_text()
        at("#st-send [data-close]").click()
        assert not errors, errors
        print("PASS: protected draft, canonical reference, consent, study, measured Skill, render, decode and distribution dialog")
    except Exception:
        print("Status", at("#st-status").text_content(), errors, page.url)
        if output:
            page.screenshot(path=output / "error.png")
        raise
    finally:
        page.close()


def check(exe, output):
    if output:
        output.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory() as directory, sync_playwright() as pw:
        root = Path(directory)
        seed(root)
        ff("-f", "lavfi", "-i", "color=red:s=320x180:r=30:d=1",
           "-f", "lavfi", "-i", "color=lime:s=320x180:r=30:d=1",
           "-f", "lavfi", "-i", "color=blue:s=320x180:r=30:d=1",
           "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0",
           "-pix_fmt", "yuv420p", "-c:v", "libx264", root / "reference.mp4")
        ff("-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=5", "-c:v", "libx264", root / "replacement.mp4")
        with server(exe, root, "./state") as (client, url):
            browser = pw.chromium.launch(headless=True, channel=os.getenv("FRAMEFLOW_BROWSER"))
            try:
                check_updates(browser, client, url)
                check_cache_age(browser, client, url)
                video_search(browser, client, url, output)
                exercise(browser, root, client, url, output)
            finally:
                browser.close()
        # Reopen the data directory in a new server after the browser exits.
        with server(exe, root, "./state") as (client, url):
            library = url + "/api/studio/drafts"
            cards = client.get(library).json()
            data = [client.get(library + "/" + card["id"]).json()["data"] for card in cards]
            assert any(d["topic"] == "这份财报里有什么" and d["trend"]["platform"] == "第一财经" for d in data)
            assert any(d["topic"] == "芯片的工作原理" and d["trend"]["url"].endswith("/v/ac789") for d in data)
            productions = [t for t in client.get(url + "/api/tasks").json() if t.get("production")]
            assert len(productions) == 1 and productions[0]["production"]["trend"]["platform"] == "AcFun"
            assert (root / productions[0]["file_path"]).is_file()
            print("PASS: both drafts, sources, production and media file survived a server restart")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else None)

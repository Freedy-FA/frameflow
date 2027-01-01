"""Check the embedded version panel, verified download and import into another library."""
import json
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright

from editor_package import inspect, make_cuts
from editor_smoke import fixtures, server
from episodes import post


def run(root, exe):
    with server(exe, root, "./from") as (c, base), sync_playwright() as pw:
        url, old, live = make_cuts(root, c, base)
        channel = os.getenv("FRAMEFLOW_BROWSER", "msedge" if os.name == "nt" else "chromium")
        browser = pw.chromium.launch(channel=channel)
        p = browser.new_page(viewport=dict(width=1440, height=960), locale="zh-CN")
        p.set_default_timeout(10000)
        errors, requests, downloads = [], [], []
        p.on("pageerror", lambda e: errors.append(str(e)))
        p.on("request", lambda r: requests.append(r.post_data_json) if r.url.endswith("/pack") else None)
        p.on("download", lambda d: downloads.append(d))
        p.on("dialog", lambda d: d.accept())
        el = p.locator
        p.goto(base + "#timeline/" + old["id"])
        el("#timeline-editor [data-ed=versions]").first.click()
        current = el("#ed-fields [data-ed=pack]").first
        named = el("[data-saved='1'] [data-ed=pack]")
        consent = el("#ed-pack input")
        save = el("#ed-pack [data-ed=save-pack]")
        current.click()
        consent.wait_for()
        assert save.is_disabled() and "3 份完整素材" in el("#ed-pack").inner_text()
        assert el("#ed-pack li").count() == 3 and not consent.is_checked()
        assert requests == [dict(revision=4, dry_run=True)]
        consent.check()
        assert save.is_enabled()
        # Switching versions must never reuse approval for a different set of originals.
        named.click()
        el("[data-saved] #ed-pack").wait_for()
        assert save.is_disabled() and not consent.is_checked()
        assert el("#ed-pack li").count() == 1
        for width in [360, 768, 1280, 1600]:
            p.set_viewport_size(dict(width=width, height=900))
            for selector in ["#ed-pack", "#ed-fields", ".ed-saved"]:
                assert el(selector).first.evaluate("e=>e.scrollWidth<=e.clientWidth+1"), (selector, width)
        el("#ed-pack [data-ed=cancel-pack]").click()
        assert not el("#ed-pack").count() and len(requests) == 2
        # Switching to a cut with a failed or mismatched preflight must also
        # revoke the previous approval, even if the server returns HTTP 200.
        named.click()
        consent.check()
        wrong = post(c, url + "/pack", revision=4, saved_revision=1, dry_run=True)
        for button, response in [
            (current, dict(status=400, json={"error": "预检失败"})),
            (current, dict(json=wrong)),
            (named, dict(json={**wrong, "source_bytes": 1})),
        ]:
            p.route("**/pack", lambda route: route.fulfill(**response), times=1)
            with p.expect_response(lambda r: r.url.endswith("/pack")):
                button.click()
            p.wait_for_function("!document.querySelector('#timeline-editor').hasAttribute('aria-busy')")
            assert not el("#ed-pack").count() and el("#ed-message.ed-error").count()
        # The browser streams large downloads, so it must check the response
        # before writing even the first chunk of an unrelated file.
        for mime, project, rev in [("text/html", live["id"], 4), ("application/zip", old["id"], 1),
                                   ("application/zip", "different", 4)]:
            current.click()
            consent.check()
            headers = {"Content-Type": mime, "X-Frameflow-Project-Id": project, "X-Frameflow-Cut-Revision": str(rev)}
            p.route("**/pack", lambda route: route.fulfill(headers=headers, body=b"wrong"), times=1)
            with p.expect_response(lambda r: r.url.endswith("/pack")):
                save.click()
            p.wait_for_function("!document.querySelector('#timeline-editor').hasAttribute('aria-busy')")
            assert not downloads and el("#ed-message.ed-error").count()
        for button, cut, rev in [(named, old, 1), (current, live, 4)]:
            button.click()
            consent.check()
            with p.expect_download() as result:
                save.click()
            download = result.value
            assert "v" + str(rev) in download.suggested_filename
            package = root / download.suggested_filename
            download.save_as(package)
            body = dict(revision=4)
            if rev == 1:
                body["saved_revision"] = 1
            assert requests[-1] == dict(body, rights_confirmed=True)
            inspect(package, cut, rev, post(c, url + "/pack", **body, dry_run=True))
        assert len(downloads) == 2
        assert c.get(url).json() == live
        # A conflicting edit after preflight cannot package the new selection.
        current.click()
        consent.check()
        post(c, url, revision=4, version=dict(action="save", name="外部修改"))
        with p.expect_response(lambda r: r.url.endswith("/pack")) as conflict:
            save.click()
        assert conflict.value.status == 409
        p.wait_for_function("()=>document.querySelector('#ed-message').textContent.includes('重新加载')")

        with server(exe, root, "./to") as (target, second):
            p.goto(second + "#timeline")
            el('[data-file="relink"]').set_input_files(package)
            p.wait_for_function("()=>location.hash.startsWith('#timeline/') && !!document.querySelector('#ed-version')")
            restored = target.get(second + "/api/studio/timelines/" + p.url.split("#timeline/")[1]).json()
            assert restored["revision"] == 1 and restored["id"] != old["id"]
            assert restored["transcript"] == live["transcript"] and not restored["versions"]
            assert not restored["review_pins"] and len(restored["assets"]) == 3
        assert not errors, json.dumps(errors, ensure_ascii=False)
        browser.close()
    print("PASS: version preflight, explicit consent, responsive layout, ZIP downloads, conflict and browser relink")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        fixtures(root)
        run(root, Path(sys.argv[1]).resolve())

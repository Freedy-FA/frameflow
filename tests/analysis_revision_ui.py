"""Two local windows editing the same reference, using only generated media."""
import os
from pathlib import Path
import sys
import tempfile

from playwright.sync_api import sync_playwright

from analysis_revision import prepare, wait_for_analysis
from editor_smoke import server


def verify(browser, root, client, base):
    old, material = prepare(root, client, base)
    url = base + "/api/tasks/" + old["id"]
    analyze = url + "/analyze"
    selector = f'[data-task="{old["id"]}"]'
    a, b = browser.new_page(), browser.new_page()
    for page in (a, b):
        page.set_default_timeout(10000)
        page.route("**/*", lambda r: r.continue_() if r.request.url.startswith(base + "/") else r.abort())
        page.goto(base)

    # Focus keeps the first window on its original revision during polling.
    card = a.locator(selector)
    card.locator(".minimum").fill("1.5")
    button = card.locator('[data-action="analyze"]')
    b.locator(selector + ' [data-action="materials"]').click()
    dialog = b.locator("#material-editor")
    assert dialog.locator("#cut-aspect").input_value() == "vertical"
    for index in (0, 1):
        dialog.locator(f'[data-shot="{index}"]').click()
        dialog.locator('[data-do="select"]').click()
    with b.expect_response(url + "/shot-plan") as response:
        dialog.locator('[data-do="save"]').click()
    assert response.value.ok, response.value.text()
    saved = response.value.json()
    assert [c["material_id"] for c in saved["shot_plan"]] == [material["id"]] * 2

    requests, warnings = [], []
    a.on("request", lambda r: requests.append(r.post_data_json) if r.url == analyze else None)
    with a.expect_response(analyze) as response:
        button.click()
    assert response.value.status == 409
    assert requests[0]["expected_updated_at"] == old["updated_at"]
    assert client.get(url).json() == saved

    a.reload()
    card.locator(".minimum").fill("1.5")

    def cancel(prompt):
        warnings.append(prompt.message)
        prompt.dismiss()

    a.once("dialog", cancel)
    button.click()
    assert len(warnings) == 1 and "配素材方案" in warnings[0]
    assert len(requests) == 1 and client.get(url).json() == saved

    a.once("dialog", lambda prompt: prompt.accept())
    with a.expect_response(analyze) as response:
        button.click()
    assert response.value.ok and len(requests) == 2
    assert requests[1]["expected_updated_at"] == saved["updated_at"]
    changed = wait_for_analysis(client, url)
    assert len(changed["analysis"]["shots"]) == 1 and not changed.get("shot_plan")
    print("Two windows, vertical material picker, stale revision, cancel and confirmed reanalysis passed.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder, sync_playwright() as pw:
        root = Path(folder)
        with server(Path(sys.argv[1]).resolve(), root) as (client, base):
            browser = pw.chromium.launch(channel=os.getenv("FRAMEFLOW_BROWSER"))
            try:
                verify(browser, root, client, base)
            finally:
                browser.close()

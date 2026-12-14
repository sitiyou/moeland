"""Exercise browser scaling, stale loads and menu picking in a WebGPU-capable browser."""

import argparse
import functools
import http.server
import threading
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def check(browser, url, model, scale):
    page = browser.new_page(
        viewport={"width": 828, "height": 720}, device_scale_factor=scale
    )
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.goto(url)
    expect(page.locator("#open")).to_be_enabled(timeout=15000)
    page.locator("#folder").set_input_files(str(model))
    expect(page.locator("#zoom")).to_have_text("100%", timeout=60000)
    canvas = page.locator("#stage canvas")
    for width, height in [(828, 720), (340, 600)]:
        page.set_viewport_size({"width": width, "height": height})
        page.wait_for_function("""() => {
          const c = document.querySelector('#stage canvas');
          return c.width === Math.round(c.clientWidth * devicePixelRatio)
              && c.height === Math.round(c.clientHeight * devicePixelRatio);
        }""")
        w, h = canvas.evaluate("c => [c.clientWidth,c.clientHeight]")
        for x, y in [(12, 12), (w - 12, 12), (12, h - 12), (w - 12, h - 12)]:
            canvas.click(position={"x": x, "y": y}, button="right")
            canvas.click(
                position={"x": min(x, w - 212) + 80, "y": min(y, h - 242) + 71}
            )
            expect(page.locator("#zoom")).to_have_text("110%")
            page.click("#less")
            expect(page.locator("#zoom")).to_have_text("100%")
    assert not errors, errors
    print("DPR", scale, "both layouts, all corners passed")
    page.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("model", type=Path)
    parser.add_argument("--chromium", default="/usr/bin/chromium")
    parser.add_argument("--flag", action="append", default=[])
    args = parser.parse_args()
    handler = functools.partial(
        http.server.SimpleHTTPRequestHandler,
        directory=Path(__file__).resolve().parents[1] / "web",
    )
    with (
        http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server,
        sync_playwright() as pw,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        browser = pw.chromium.launch(
            headless=False, executable_path=args.chromium, args=args.flag
        )
        try:
            for ratio in [1, 1.25, 1.5, 2]:
                check(
                    browser,
                    f"http://127.0.0.1:{server.server_port}",
                    args.model.resolve(),
                    ratio,
                )
        finally:
            browser.close()
            server.shutdown()

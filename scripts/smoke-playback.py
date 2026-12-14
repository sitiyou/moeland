"""Exercise browser scaling, stale loads and menu picking in a WebGPU-capable browser."""

import argparse
import functools
import http.server
import json
import subprocess
import threading
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def check(browser, url, model):
    root = Path(__file__).resolve().parents[1]
    native = subprocess.check_output(
        [root / "target/release/examples/trace", next(model.glob("*.model3.json"))]
    )
    reference = [json.loads(row)["parameters"] for row in native.splitlines()]
    page = browser.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(url)
    expect(page.locator("#open")).to_be_enabled(timeout=15000)
    page.evaluate("""() => {
        const input=document.createElement('input');
        input.type="file";input.id="extra";input.webkitdirectory=true;input.hidden=true;
        document.body.append(input);
    }""")
    field = page.locator("#extra")
    field.set_input_files(str(model))
    result = field.evaluate((root / "scripts/playback.js").read_text())
    trace = result.pop("trace")
    diff = max(
        abs(p["value"] - v)
        for frame, actual in zip(reference, trace, strict=True)
        for p, v in zip(frame, actual, strict=True)
    )
    frames = sorted(result.pop("intervals"))
    print(
        model.name,
        result,
        "p50/p95/p99",
        [frames[int(len(frames) * i)] for i in (0.5, 0.95, 0.99)],
        "max error",
        diff,
        flush=True,
    )
    assert diff < 0.001, diff
    assert not errors, errors
    page.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("model", nargs="+", type=Path)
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
            for model in args.model:
                check(
                    browser,
                    f"http://127.0.0.1:{server.server_port}",
                    model.resolve(),
                )
        finally:
            browser.close()
            server.shutdown()

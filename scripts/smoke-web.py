"""Use a local model and an existing WebGPU-capable Chromium session environment."""

import argparse
import functools
import http.server
import threading
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageChops
from playwright.sync_api import expect, sync_playwright


def test(page, model, url, parameter):
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on(
        "console", lambda msg: errors.append(msg.text) if msg.type == "error" else None
    )
    page.goto(url)
    expect(page.locator("#open")).to_be_enabled(timeout=15000)
    page.locator("#folder").set_input_files(str(model))
    zoom = page.locator("#zoom")
    expect(zoom).to_have_text("100%", timeout=60000)
    canvas = page.locator("#stage canvas")

    # Read the composited canvas, since a responsive toolbar can hide a lost GPU.
    def capture():
        return Image.open(BytesIO(canvas.screenshot())).convert("RGB")

    def has_portrait(image):
        # The pale pink stage has no dark pixels. A clothed portrait should have many.
        return sum(image.convert("L").histogram()[:190]) > 1000

    initial = capture()
    assert has_portrait(initial), errors
    page.click("#menu")
    changed = ImageChops.difference(capture(), initial).convert("L").histogram()
    assert sum(changed[35:]) > 600, "expected visible menu on top of portrait"
    bounds = canvas.bounding_box()
    canvas.click(position={"x": bounds["width"] - 120, "y": bounds["height"] - 146})
    expect(zoom).to_have_text("110%")
    page.click("#less")
    expect(zoom).to_have_text("100%")
    page.set_viewport_size({"width": 390, "height": 720})
    page.wait_for_timeout(350)
    assert has_portrait(capture()), "empty mobile canvas"
    if parameter:
        # A second, independent canvas with DOM UI and no built-in menu.
        page.evaluate("""() => {
            const input = document.createElement("input");
            input.type = "file";
            input.id = "extra";
            input.webkitdirectory = true;
            input.hidden = true;
            document.body.append(input);
        }""")
        page.locator("#extra").set_input_files(str(model))
        page.evaluate("""async () => {
            const { references, Moeland } = await import("/pkg/moeland_web.js");
            const files = [...document.querySelector("#extra").files];
            const manifest = files.find(f => f.name.endsWith(".model3.json"));
            const root = manifest.webkitRelativePath.slice(0, -manifest.name.length);
            const names = references(new Uint8Array(await manifest.arrayBuffer()));
            const [moc, ...textures] = await Promise.all(names.map(async name =>
                new Uint8Array(await files.find(f => f.webkitRelativePath === root + name).arrayBuffer())));
            const layer = document.createElement("canvas");
            layer.id = "second";
            layer.width = 360;
            layer.height = 500;
            layer.style.cssText = "position:fixed; inset:0; background:white";
            document.body.append(layer);
            window.extraViewer = await Moeland.create(layer,moc,textures,false);
            extraViewer.draw();
        }""")
        extra = page.locator("#second")
        before = Image.open(BytesIO(extra.screenshot())).convert("RGB")
        page.evaluate(
            """id => {
            for (const fn of [() => extraViewer.menu(0,0),
                              () => extraViewer.setParameter("missing_moeland_parameter",0)]) {
                let rejected = false;
                try { fn(); } catch { rejected = true; }
                if (!rejected) throw Error("expected error");
            }
            extraViewer.setParameter(id, 20);
            extraViewer.draw();
        }""",
            parameter,
        )
        after = Image.open(BytesIO(extra.screenshot())).convert("RGB")
        assert ImageChops.difference(before, after).getbbox(), (
            "parameter had no visible effect"
        )
        page.evaluate("extraViewer.free(); document.querySelector('#second').remove()")
        page.click("#more")
        expect(zoom).to_have_text("110%")
        assert has_portrait(capture()), "first canvas lost after releasing second"
        print("Independent canvases, disabled menu, parameter and release passed")
    assert not errors, errors
    print("Rendered portrait, menu, zoom reversal and resize passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model_dir", type=Path)
    parser.add_argument(
        "--parameter", help="also test a parameter whose value 20 changes the image"
    )
    parser.add_argument("--chromium", default="/usr/bin/chromium")
    parser.add_argument("--flag", action="append", default=[])
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1] / "web"
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=root)
    with (
        http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server,
        sync_playwright() as pw,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        browser = pw.chromium.launch(
            headless=False, executable_path=args.chromium, args=args.flag
        )
        try:
            test(
                browser.new_page(viewport={"width": 1010, "height": 780}),
                args.model_dir.resolve(strict=True),
                f"http://127.0.0.1:{server.server_port}",
                args.parameter,
            )
        finally:
            browser.close()
            server.shutdown()

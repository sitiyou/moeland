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

    def difference(a, b):
        assert a.size == b.size
        # The compositor can round unchanged RGB channels by one level.
        return max(hi for _, hi in ImageChops.difference(a, b).getextrema())

    page.evaluate("""async () => {
        const {Moeland} = await import("/pkg/moeland_web.js");
        const advance = Moeland.prototype.advance;
        const draw = Moeland.prototype.draw;
        window.steps = [];
        window.submissions = 0;
        Moeland.prototype.advance = function(dt) { window.activePlayer = this; steps.push(dt); return advance.call(this,dt); };
        Moeland.prototype.draw = function() { submissions++; return draw.call(this); };
    }""")
    page.wait_for_function("steps.length > 3")
    canvas.evaluate("c => c.style.transform='translateY(200vh)'")
    page.wait_for_timeout(250)
    tick_count = page.evaluate("steps.length")
    page.wait_for_timeout(350)
    assert tick_count == page.evaluate("steps.length"), "offscreen clock still running"
    canvas.evaluate("c=>c.style.transform=''")
    page.wait_for_function(f"steps.length > {tick_count}")
    assert page.evaluate(f"steps[{tick_count}]") == 0, (
        "suspended time leaked into physics"
    )
    rect = canvas.bounding_box()
    center = (rect["x"] + rect["width"] / 2, rect["y"] + rect["height"] / 2)
    page.mouse.click(*center)
    page.wait_for_function("!!activePlayer.reaction", timeout=2000)
    page.wait_for_function("!activePlayer.reaction", timeout=5000)
    page.mouse.move(*center)
    page.mouse.down()
    page.mouse.move(center[0] - 42, center[1], steps=4)
    assert page.evaluate("activePlayer.reaction") == "drag"
    page.mouse.up()
    assert not page.evaluate("activePlayer.reaction")
    page.click("#studio")
    page.click("#interactions summary")
    page.click("#recenter")
    page.select_option("#activity", "1")
    page.select_option("#activity", "2")
    page.click("#interactions summary")
    print("Web tap, release, drag and interaction settings passed")
    # The gaze fixture has a neutral expression in slot 2. Labels belong to the model.
    neutral = page.locator('.choice-group:visible button[value="expression/2"]')
    if neutral.count() and page.evaluate(
        "activePlayer.parameters().some(p => p.id === 'ParamEyeBallX')"
    ):
        neutral.first.click()
        page.locator("#panel strong").hover()
        page.wait_for_function(
            "activePlayer.parameters().find(p => p.id === 'ParamEyeBallX').value < -0.5"
        )
        bounds = canvas.bounding_box()
        page.mouse.move(
            bounds["x"] + bounds["width"] * 0.9, bounds["y"] + bounds["height"] / 2
        )
        page.wait_for_function(
            "activePlayer.parameters().find(p => p.id === 'ParamEyeBallX').value > 0.5"
        )
        page.locator(".choice-group:visible .choice-hint button").click()
        # Start both previews from one frozen pose. Change the pointer only
        # after cloning, so a preview that never follows it yields equal pixels.
        page.click("#pause")
        frozen = capture()

        def preview_at(x):
            page.evaluate(
                """x => {
                const p = activePlayer;
                p.preview();
                p.lookAt(0, 0);
                p.preview("expression/2");
                p.lookAt(x, 0);
                for (let i = 0; i < 30; ++i) p.advance(1 / 60);
                p.draw();
            }""",
                x,
            )
            return capture()

        assert difference(preview_at(-0.8), preview_at(0.8)) > 8, "preview ignored gaze"
        page.evaluate("activePlayer.preview(); activePlayer.draw()")
        assert difference(frozen, capture()) <= 1, "preview moved the paused portrait"
        page.click("#pause")
        print("Web gaze on panel, canvas and expression preview passed")
    wardrobe = page.locator(".categories button", has_text="Outfits")
    if wardrobe.count():
        wardrobe.click()
        items = page.locator(".choice-group:visible .choice-grid button")
        if items.count() >= 4:
            page.click("#pause")
            page.wait_for_timeout(200)
            frozen = capture()
            item = items.nth(3)
            item.hover()
            page.wait_for_timeout(500)
            expect(item).to_have_attribute("aria-pressed", "false")
            assert difference(frozen, capture()) > 8, "hover did not change portrait"
            # Observe every preview change, including any one-frame rollback.
            page.evaluate("""() => {
                const preview = activePlayer.preview;
                window.previewLog = [];
                activePlayer.preview = function(id) {
                    previewLog.push(id ?? null);
                    return preview.call(this, id);
                };
            }""")
            left = items.nth(2)
            box = left.bounding_box()
            page.mouse.move(box["x"] + box["width"] + 2, box["y"] + box["height"] / 2)
            page.wait_for_timeout(30)
            left.hover()
            page.wait_for_function("previewLog.includes('outfit/2')", timeout=2000)
            assert page.evaluate("previewLog") == ["outfit/2"]
            page.evaluate("delete activePlayer.preview")
            wardrobe.hover()
            page.wait_for_timeout(200)
            assert difference(frozen, capture()) <= 1, (
                "hover failed to restore paused pose"
            )
            item.click()
            expect(item).to_have_attribute("aria-pressed", "true")
            assert difference(frozen, capture()) > 8, "click did not change outfit"
            confirmed = capture()
            left.hover()
            page.wait_for_timeout(250)
            wardrobe.hover()
            page.wait_for_timeout(200)
            assert difference(confirmed, capture()) <= 1, "lost confirmed outfit"
            page.locator(".choice-group:visible .choice-hint button").click()
            assert difference(frozen, capture()) <= 1, "outfit reset failed"
            page.click("#pause")
            print("Web hover, rollback, selection and reset passed")
    page.locator("#panel summary").first.click()
    expect(page.locator("#layers div")).to_have_count(7)
    page.click("#studio")
    initial = capture()
    assert has_portrait(initial), errors
    page.click("#pause")
    expect(page.locator("#pause")).to_have_text("Resume")
    count = page.evaluate("submissions")
    page.wait_for_timeout(300)
    assert count == page.evaluate("submissions"), "paused renderer still submitting"
    page.click("#pause")
    expect(page.locator("#pause")).to_have_text("Pause")
    page.click("#menu")
    changed = ImageChops.difference(capture(), initial).convert("L").histogram()
    assert sum(changed[35:]) > 600, "expected visible menu on top of portrait"
    bounds = canvas.bounding_box()
    canvas.click(position={"x": bounds["width"] - 120, "y": bounds["height"] - 182})
    expect(zoom).to_have_text("110%")
    page.click("#less")
    expect(zoom).to_have_text("100%")
    page.locator("#more").evaluate("b => { for (let i=0; i<28; i++) b.click() }")
    expect(zoom).to_have_text("1000%")
    page.click("#less")
    expect(zoom).to_have_text("985%")
    page.locator("#less").evaluate("b => { for (let i=0; i<24; i++) b.click() }")
    expect(zoom).to_have_text("100%")
    page.set_viewport_size({"width": 390, "height": 720})
    page.wait_for_timeout(350)
    assert has_portrait(capture()), "empty mobile canvas"
    page.click("#studio")
    panel = page.locator("#panel").bounding_box()
    stage = canvas.bounding_box()
    assert stage["y"] + stage["height"] <= panel["y"] + 1
    assert has_portrait(capture()), "mobile panel covered the portrait"
    page.click("#studio")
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
            const { Moeland } = await import("/pkg/moeland_web.js");
            const { readModel } = await import("/assets.js");
            const { moc, textures } = await readModel([...document.querySelector("#extra").files]);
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
            const param = () => extraViewer.parameters().find(p => p.id === id);
            const initial = param();
            if (!initial || initial.pinned || initial.default !== initial.value)
                throw Error("wrong initial parameter snapshot");
            let invalid = false;
            try { extraViewer.setParameter(id, initial.max + 100); }
            catch { invalid = true; }
            if (!invalid || param().pinned) throw Error("accepted invalid parameter value");
            extraViewer.setParameter(id, 20);
            extraViewer.lookAt(-1, 1);
            extraViewer.advance(0.05);
            if (param().value !== 20 || !param().pinned)
                throw Error("manual value was overridden");
            extraViewer.paused = true;
            if (extraViewer.advance(1) || extraViewer.elapsed !== 0.05 || extraViewer.needsTick)
                throw Error("paused clock advanced");
            extraViewer.resetParameter(id);
            if (param().value !== initial.default || param().pinned)
                throw Error("failed to reset parameter");
            extraViewer.setParameter(id, 20);
            extraViewer.draw();
        }""",
            parameter,
        )
        after = Image.open(BytesIO(extra.screenshot())).convert("RGB")
        assert difference(before, after) > 8, "parameter had no visible effect"
        page.evaluate("extraViewer.free(); document.querySelector('#second').remove()")
        page.click("#more")
        expect(zoom).to_have_text("110%")
        assert has_portrait(capture()), "first canvas lost after releasing second"
        print("Independent canvases, disabled menu, parameter and release passed")
        page.goto(url + "/editor.html")
        expect(page.locator("#open")).to_be_enabled(timeout=15000)
        page.locator("#folder").set_input_files(str(model))
        expect(page.locator("#filter")).to_be_enabled(timeout=60000)
        page.fill("#filter", parameter)
        page.select_option("#parameter", parameter)
        original = capture()
        default_value = page.locator("#value").inner_text()
        page.locator("#slider").evaluate("""input => {
            input.value = "20";
            input.dispatchEvent(new Event("input"));
        }""")
        expect(page.locator("#value")).to_have_text("20.00")
        assert difference(original, capture()) > 8, "slider had no effect"
        page.click("#reset")
        expect(page.locator("#value")).to_have_text(default_value)
        assert difference(original, capture()) <= 1, "reset pose differs"
        print("Parameter editor and reset passed")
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

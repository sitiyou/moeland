"""Record a board-level Linux GPU baseline for one trusted, clothed model."""

import argparse
import json
import os
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def samples(device):
    watts = next(device.glob("hwmon/*/power1_average"))
    values = []
    for _ in range(12):
        values.append(int(watts.read_text()) / 1e6)
        time.sleep(0.25)
    return {
        "watts": values,
        "median": statistics.median(values),
        "vram": int((device / "mem_info_vram_used").read_text()),
    }


def native(model, device):
    folder = Path("target/release").resolve()

    def ctl(*args):
        return json.loads(
            subprocess.check_output([folder / "moelandctl", *args], timeout=10)
        )

    socket = Path(os.environ["XDG_RUNTIME_DIR"]) / "moeland.sock"
    if socket.exists():
        raise RuntimeError("run baseline when moeland is stopped")
    with tempfile.TemporaryDirectory() as config:
        path = Path(config) / "moeland"
        path.mkdir()
        (path / "config.toml").write_text("locked = true\n")
        baseline = samples(device)
        proc = subprocess.Popen(
            [folder / "moeland", next(model.glob("*.model3.json"))],
            env=dict(os.environ, XDG_CONFIG_HOME=config),
        )
        try:
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError("startup failed")
                if socket.exists():
                    break
                time.sleep(0.025)
            first = ctl("status")
            assert first["locked"]
            ctl("play", "motion/Emote/0")
            time.sleep(0.35)
            ctl("play", "motion/Emote/1")
            time.sleep(0.55)
            ctl("play", "motion/Emote/2")
            time.sleep(0.65)
            motion = ctl("status")
            for _ in range(4):
                ctl("reload")
            ctl("pause")
            time.sleep(0.6)
            before = ctl("status")
            paused = samples(device)
            after = ctl("status")
            assert before["elapsed"] == after["elapsed"]
            hwm = next(
                s
                for s in Path(f"/proc/{proc.pid}/status").read_text().splitlines()
                if s.startswith("VmHWM")
            )
            print(
                json.dumps(
                    {
                        "first": first,
                        "playing": motion,
                        "switch_ms": after["switch_ms"],
                        "base": baseline,
                        "idle": paused,
                        "rss": hwm,
                    }
                )
            )
            ctl("quit")
            assert proc.wait(timeout=5) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


def browser(model, device, flags):
    import functools
    import http.server
    import threading

    from playwright.sync_api import expect, sync_playwright

    handler = functools.partial(
        http.server.SimpleHTTPRequestHandler, directory=Path("web").resolve()
    )
    with (
        http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server,
        sync_playwright() as pw,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        chromium = pw.chromium.launch(
            headless=False, executable_path="/usr/bin/chromium", args=flags
        )
        try:
            page = chromium.new_page(viewport={"width": 828, "height": 720})
            page.goto(f"http://127.0.0.1:{server.server_port}/")
            expect(page.locator("#open")).to_be_enabled(timeout=15000)
            memory = "async()=> (await (await import('/pkg/moeland_web.js')).default()).memory.buffer.byteLength"
            initial = page.evaluate(memory)
            baseline = samples(device)
            page.locator("#folder").set_input_files(str(model))
            expect(page.locator("#zoom")).to_have_text("100%", timeout=60000)
            page.click("#pause")
            page.wait_for_timeout(600)
            idle = samples(device)
            peak = page.evaluate(memory)
            size = page.locator("canvas").evaluate("c=>[c.width,c.height]")
            print(
                json.dumps(
                    {
                        "browser": chromium.version,
                        "size": size,
                        "base": baseline,
                        "idle": idle,
                        "initial": initial,
                        "heap": peak,
                    }
                )
            )
        finally:
            chromium.close()
            server.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("model", type=Path)
    parser.add_argument("device", type=Path)
    parser.add_argument("--browser", action="store_true")
    parser.add_argument("--flag", action="append", default=[])
    args = parser.parse_args()
    if args.browser:
        browser(args.model.resolve(), args.device, args.flag)
    else:
        native(args.model.resolve(), args.device)

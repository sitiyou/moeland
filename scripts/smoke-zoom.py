"""Check a paused portrait against its initial silhouette at every desktop zoom."""

import argparse
import io
import json
import subprocess
import time
from pathlib import Path

from PIL import Image, ImageChops


def screenshot():
    return Image.open(io.BytesIO(subprocess.check_output(["grim", "-"]))).convert("RGB")


def check(binary, manifest):
    def ctl(*args):
        return json.loads(
            subprocess.check_output([binary.with_name("moelandctl"), *args])
        )

    baseline = screenshot()
    app = subprocess.Popen([binary, manifest])
    try:
        for _ in range(100):
            assert app.poll() is None
            time.sleep(0.1)
            if ImageChops.difference(screenshot(), baseline).getbbox():
                break
        ctl("pause")
        time.sleep(0.2)
        status = ctl("status")

        def zoom(up):
            width, height = status["buffer"]
            x, y = status["origin"]
            # Sway sends one wheel event per press command.
            subprocess.run(
                [
                    "swaymsg",
                    f"seat seat0 cursor set {x + width // 2} {y + height // 2}; seat seat0 cursor press button{4 if up else 5}",
                ],
                check=True,
                stdout=subprocess.DEVNULL,
            )
            time.sleep(0.18)
            return ctl("status")

        def size():
            image = ImageChops.difference(screenshot(), baseline).convert("L")
            x1, y1, x2, y2 = image.point(lambda p: 255 if p > 40 else 0).getbbox()
            return x2 - x1, y2 - y1

        initial = size()
        print("baseline", initial, flush=True)
        for i in range(1, 12):
            status = zoom(True)
            actual = size()
            scale = min(1.1**i, 2.4)
            print(i, status["zoom"], status["buffer"], actual, flush=True)
            assert abs(status["zoom"] - scale) < 1e-4
            for base, measured in zip(initial, actual, strict=True):
                assert abs(base * scale - measured) < 5, (base, scale, measured)
            for start, span, limit in zip(
                status["origin"], status["buffer"], baseline.size, strict=True
            ):
                assert 0 <= start <= limit - span
        for i in range(9, -1, -1):
            status = zoom(False)
            assert abs(status["zoom"] - 1.1**i) < 1e-4, status
        assert status["buffer"] == [420, 600] and status["origin"] == [1500, 840]
        assert size() == initial
        ctl("quit")
        assert app.wait(timeout=5) == 0
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/moeland"))
    args = parser.parse_args()
    outputs = json.loads(
        subprocess.check_output(["swaymsg", "-t", "get_outputs", "-r"])
    )
    if [o["name"] for o in outputs] != ["HEADLESS-1"] or outputs[0]["rect"] != {
        "x": 0,
        "y": 0,
        "width": 1920,
        "height": 1440,
    }:
        raise SystemExit("requires an isolated 1920x1440 HEADLESS-1")
    check(args.binary.resolve(), args.manifest.resolve())

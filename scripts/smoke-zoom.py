"""Check a paused portrait against its initial silhouette at every desktop zoom."""

import argparse
import io
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageStat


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
        for i in range(1, 28):
            status = zoom(True)
            actual = size()
            scale = min(1.1**i, 10)
            print(i, status["zoom"], status["buffer"], actual, flush=True)
            assert abs(status["zoom"] - scale) < 1e-4
            canvas = [round(v * status["zoom"]) for v in (420, 600)]
            assert status["canvas"] == canvas, status
            assert status["buffer"] == [
                min(v, limit) for v, limit in zip(canvas, baseline.size, strict=True)
            ], status
            if canvas[1] <= baseline.height:
                for base, measured in zip(initial, actual, strict=True):
                    assert abs(base * scale - measured) < 5, (base, scale, measured)
            for start, span, limit in zip(
                status["origin"], status["buffer"], baseline.size, strict=True
            ):
                assert 0 <= start <= limit - span
        for i in range(24, -1, -1):
            status = zoom(False)
            assert abs(status["zoom"] - 1.1**i) < 1e-4, status
        assert status["buffer"] == [420, 600] and status["origin"] == [1500, 840]
        assert size() == initial

        # Verify the actual frozen pixels move with the pointer when both
        # dimensions are capped, including a second grab after releasing.
        for _ in range(25):
            status = zoom(True)
        assert status["zoom"] == 10
        with tempfile.TemporaryDirectory() as frames:
            subprocess.run(
                [binary.parent / "examples" / "drag-test"],
                check=True,
                env=dict(
                    os.environ,
                    MOELAND_TEST_DISPLAY=os.environ["XDG_RUNTIME_DIR"],
                    MOELAND_TEST_FRAMES=frames,
                ),
            )
            reference = Image.open(Path(frames) / "0_0.png").convert("RGB")
            expected = reference.crop((160, 120, 1760, 1320))
            for x, y in [(1080, 640), (960, 720)]:
                path = Path(frames) / f"{x - 2100}_{y - 3000}.png"
                image = Image.open(path).convert("RGB")
                actual = image.crop((x - 800, y - 600, x + 800, y + 600))
                error = max(
                    ImageStat.Stat(ImageChops.difference(actual, expected)).mean
                )
                print("10x drag", x, y, "error", error, flush=True)
                assert error < 0.5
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

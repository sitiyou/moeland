"""Exercise the linked library and inspect actual model cards in private 1280x900 Sway."""

import argparse
import io
import json
import os
import runpy
import subprocess
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

input_at = runpy.run_path(str(Path(__file__).with_name("smoke-picker.py")))["input_at"]


def check(binary, library, initial):
    def ctl(*args):
        return json.loads(
            subprocess.check_output([binary.with_name("moelandctl"), *args])
        )

    outputs = json.loads(subprocess.check_output(["swaymsg", "-rt", "get_outputs"]))
    assert [o["name"] for o in outputs] == ["HEADLESS-1"]
    assert outputs[0]["rect"] == {"x": 0, "y": 0, "width": 1280, "height": 900}
    assert os.environ["XDG_CONFIG_HOME"] == os.environ["XDG_RUNTIME_DIR"] + "/config"
    config = Path(os.environ["XDG_CONFIG_HOME"]) / "moeland"
    config.mkdir(parents=True)
    assert os.environ["XDG_DATA_HOME"] == os.environ["XDG_RUNTIME_DIR"] + "/data"
    link = Path(os.environ["XDG_DATA_HOME"]) / "moeland/models"
    link.parent.mkdir(parents=True)
    link.symlink_to(library, target_is_directory=True)
    model = link / (library / initial).resolve(strict=True).relative_to(library)
    (config / "config.toml").write_text(f'model = "{model}"\npaused = true\n')
    app = subprocess.Popen([binary])
    try:
        for _ in range(100):
            assert app.poll() is None
            if (config.parents[1] / "moeland.sock").exists():
                break
            time.sleep(0.1)
        ids = ctl("list")
        assert ids == sorted(
            str(p.relative_to(link)) for p in link.rglob("*.model3.json")
        )
        assert ctl("refresh") == len(ids)
        start = ctl("status")
        assert start["model"] == str(model.resolve()) and start["paused"]
        current = ids.index(str(model.relative_to(link)))
        time.sleep(0.4)
        input_at(1070, 540, 3)
        x, y, w, h = ctl("status")["menu"]

        def at(dx, dy, button=None):
            input_at(x + dx, y + dy, button)

        def grab():
            data = subprocess.check_output(["grim", "-g", f"{x},{y} {w}x{h}", "-"])
            return Image.open(io.BytesIO(data)).convert("RGB")

        def photo(menu, slot):
            left = round(16 + slot % 3 * 254 / 3)
            top = 121 + slot // 3 * 108
            return menu.crop((left, top, left + 72, top + 77))

        def ready(count=6):
            for _ in range(120):
                menu = grab()
                if all(photo(menu, i).getcolors(300) is None for i in range(count)):
                    return menu
                time.sleep(0.1)
            menu.save("target/library-failed.png")
            raise AssertionError("missing model portraits")

        at(196, 62, 1)
        original = ready()
        original.save("target/library-current.png")
        assert ctl("refresh") == len(ids)
        assert ImageChops.difference(original, ready()).getbbox() is None
        at(50, 154)
        hovered = grab()
        hovered.save("target/library-hover.png")
        assert ImageChops.difference(photo(hovered, 0), photo(original, 0)).getbbox()
        assert ctl("status")["model"] == start["model"]
        at(275, 119, 1)
        first = ready()
        first.save("target/library-first.png")
        for row in range(1, (len(ids) + 2) // 3 - 1):
            at(275, 190, 5)
            menu = ready(min(6, len(ids) - row * 3))
            for col in range(3):
                diff = ImageChops.difference(photo(first, 3 + col), photo(menu, col))
                mean = max(ImageStat.Stat(diff).mean)
                if mean > 1:
                    menu.save("target/library-after.png")
                assert mean <= 1, (row, col, mean, diff.getextrema())

            if row == 18:
                menu.save("target/library-sample.png")
                subprocess.run(
                    [
                        "grim",
                        "-g",
                        f"{x - 16},280 {1296 - x}x620",
                        "target/library-demo.png",
                    ],
                    check=True,
                )
            first = menu
            print("Viewed", min(len(ids), row * 3 + 6), "of", len(ids), flush=True)
        at(235, 96, 1)
        located = ready()
        assert (
            ImageChops.difference(photo(original, 0), photo(located, 0)).getbbox()
            is None
        )
        before = ctl("status")
        assert (
            before["model"] == start["model"] and before["elapsed"] == start["elapsed"]
        )
        # Select a different card even when the current model starts a row.
        row = min(current // 3, (len(ids) - 1) // 3 - 1)
        column = int(current == row * 3)
        at(50 + 85 * column, 154, 1)
        after = ctl("status")
        assert after["menu"] is None and after["model"] == str(
            (link / ids[row * 3 + column]).resolve()
        )
        assert after["model"] != before["model"]
        query = model.name.swapcase()
        assert ctl("list", query) == [
            name for name in ids if query.lower() in name.lower()
        ]
        for name in ids:
            assert ctl("load", name)
            assert ctl("status")["model"] == str((link / name).resolve(strict=True))
        bad = subprocess.run(
            [binary.with_name("moelandctl"), "load", "../unknown"],
            check=False,
            capture_output=True,
        )
        assert bad.returncode != 0 and b"unknown model" in bad.stderr
        assert ctl("status")["model"] == str((link / ids[-1]).resolve(strict=True))
        assert ctl("reload")
        assert ctl("quit") and app.wait(timeout=10) == 0
        print("Paused card rendering, hover, scrolling, locate and switching passed.")
    finally:
        if app.poll() is None:
            app.terminate()
            app.wait(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("library", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/moeland"))
    parser.add_argument(
        "initial", type=Path, help="initial manifest relative to the library"
    )
    args = parser.parse_args()
    check(args.binary.resolve(), args.library.resolve(strict=True), args.initial)

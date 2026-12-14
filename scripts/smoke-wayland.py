"""Run only within an isolated headless Sway, 1920x1440, black background."""

import argparse
import io
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageChops, ImageFilter, ImageStat


def sway(command):
    subprocess.run(["swaymsg", command], check=True, stdout=subprocess.DEVNULL)


def screen():
    data = subprocess.check_output(["grim", "-"])
    return Image.open(io.BytesIO(data)).convert("RGB")


def cursor(x, y):
    sway(f"seat seat0 cursor set {x} {y}")


def button(n, pressed):
    action = "press" if pressed else "release"
    sway(f"seat seat0 cursor {action} button{n}")


def click(n):
    button(n, True)
    button(n, False)
    time.sleep(0.22)


def check_crops(folder, start, scale):
    # A correct origin alone is insufficient: a compositor may fit the entire
    # portrait into the visible area. Compare it with the same frozen pixels.
    sx, sy = start
    reference = Image.open(folder / f"{sx}_{sy}.png").convert("RGB")
    width, height = reference.size
    errors = []
    for frame in folder.glob("*.png"):
        x, y = map(int, frame.stem.split("_"))
        if (x, y) == (sx, sy):
            continue
        dx, dy = round((sx - x) * scale), round((sy - y) * scale)
        left, top = max(0, round(x * scale)), max(0, round(y * scale))
        right, bottom = min(width, width - dx), min(height, height - dy)
        actual = Image.open(frame).convert("RGB").crop((left, top, right, bottom))
        expected = reference.crop((left + dx, top + dy, right + dx, bottom + dy))
        if scale in (1, 2):
            diff = ImageChops.difference(actual, expected)
            assert diff.getbbox() is None, (frame.name, diff.getbbox())
        else:
            # Fractional positions can sample between adjacent pixels.
            low = expected.filter(ImageFilter.MinFilter(3))
            high = expected.filter(ImageFilter.MaxFilter(3))
            diff = ImageChops.add(
                ImageChops.subtract(low, actual), ImageChops.subtract(actual, high)
            )
        error = max(ImageStat.Stat(diff).mean)
        assert error < 0.5, (frame.name, error)
        errors.append(error)
    assert len(errors) == 7, errors
    print("maximum crop error", max(errors), flush=True)


def check_output_gaze(cli, w, h):
    def tracking(x, y, axis="ParamAngleY"):
        cursor(x, y)
        time.sleep(0.55)
        values = json.loads(subprocess.check_output([cli, "parameters"]))
        return next(p["layers"]["tracking"] for p in values if p["id"] == axis)

    # Cross the silhouette once, then change direction twice without ever
    # re-entering it. This also catches buffer vs logical coordinate mistakes.
    assert tracking(w - 210, h - 360) > 0.1
    below = tracking(30, h - 180)
    above = tracking(30, h - 420)
    back = tracking(30, h - 180)
    assert below < -0.1 and above > 0.1 and abs(back - below) < 0.2, (
        below,
        above,
        back,
    )
    # Both samples are left of the entire canvas. Turning must continue
    # across the desktop instead of saturating just outside the portrait.
    near = tracking(w - 460, h - 300, "ParamAngleX")
    far = tracking(30, h - 300, "ParamAngleX")
    assert far < near - 0.2 and near < 0, (far, near)
    status = json.loads(subprocess.check_output([cli, "status"]))
    assert status["gaze"] == "output", status
    assert status["origin"] == [w - 420, h - 600], status
    print("gaze in transparent area", below, above, back, near, far, flush=True)


def check_panel(cli, w, h):
    # Reserve the same strip as a desktop panel, without moving the overlay.
    sway("bar moeland-test position top")
    sway("bar moeland-test height 41")
    try:
        for _ in range(50):
            workspaces = json.loads(
                subprocess.check_output(["swaymsg", "-rt", "get_workspaces"])
            )
            if workspaces[0]["rect"]["y"] == 41:
                break
            time.sleep(0.05)
        else:
            raise AssertionError("test panel did not reserve 41 pixels")
        check_output_gaze(cli, w, h)
    finally:
        sway("bar moeland-test mode invisible")
        time.sleep(0.25)


def check(binary, manifest, scale):
    sway(f"output HEADLESS-1 scale {scale}")
    time.sleep(0.3)
    baseline = screen()
    app = subprocess.Popen([binary, manifest])

    def status_now():
        return json.loads(
            subprocess.check_output([binary.parent / "moelandctl", "status"])
        )

    def menu_click(x, y):
        left, top, width, height = status_now()["menu"]
        assert 0 <= x < width and 0 <= y < height
        cursor(left + x, top + y)
        click(1)

    def enlarge():
        menu_click(152, 366)
        menu_click(261, 23)
        assert status_now()["menu"] is None

    def bounds():
        image = ImageChops.difference(screen(), baseline).convert("L")
        return image.point(lambda p: 255 if p > 40 else 0).getbbox()

    try:
        for _ in range(120):
            assert app.poll() is None
            time.sleep(0.1)
            if bounds():
                break
        before = bounds()
        assert before, "blank overlay"
        w, h = (round(v / scale) for v in baseline.size)
        if scale == 1:
            check_panel(binary.parent / "moelandctl", w, h)
        else:
            check_output_gaze(binary.parent / "moelandctl", w, h)
        x, y = w - 210, h - 360
        cursor(x, y)
        click(3)
        opened = status_now()
        assert opened["canvas_origin"] == [w - 420, h - 600]
        left, top, width, height = opened["menu"]
        assert left >= 0 and left + width < x and 0 <= top <= h - height
        if scale != 1:
            assert opened["cursor_units"] == "pixels", opened
        cli = binary.parent / "moelandctl"
        subprocess.run([cli, "pause"], check=True)
        subprocess.run(
            [binary.parent / "examples" / "drag-test"],
            check=True,
            env=dict(os.environ, MOELAND_TEST_DISPLAY=os.environ["XDG_RUNTIME_DIR"]),
        )
        menu_click(152, 366)
        zoomed = status_now()
        assert zoomed["menu"][1] == min(h - height, h - 330 - height // 2)
        assert zoomed["menu"][0] < left
        menu_click(261, 23)
        assert status_now()["menu"] is None
        larger = bounds()
        assert larger[1] < before[1], (before, larger)
        cursor(x, y)
        time.sleep(0.2)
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
            check_crops(Path(frames), (w - 462, h - 660), scale)
        subprocess.run([binary.parent / "moelandctl", "resume"], check=True)
        time.sleep(0.2)
        moved = bounds()
        dx, dy = 190, 80
        assert abs((larger[0] - moved[0]) / scale - dx) < 25, (larger, moved)
        assert abs((larger[1] - moved[1]) / scale - dy) < 25, (larger, moved)
        status = json.loads(
            subprocess.check_output([binary.parent / "moelandctl", "status"])
        )
        assert status["logical"] == [462, 660], status
        assert status["origin"] == [w - 462 - dx, h - 660 - dy], status
        x, y = w - 231 - dx, h - 396 - dy
        # Releasing must restore click-through and translate menu picking with
        # the child. If the empty corner opens a menu, the next click closes it.
        cursor(20, 20)
        click(3)
        cursor(x, y)
        click(3)
        enlarge()
        status = json.loads(
            subprocess.check_output([binary.parent / "moelandctl", "status"])
        )
        assert abs(status["zoom"] - 1.21) < 0.001, status

        if scale == 2:
            assert status["origin"][1] < 0, status
            subprocess.run([binary.parent / "moelandctl", "restore"], check=True)
            restored = json.loads(
                subprocess.check_output([binary.parent / "moelandctl", "status"])
            )
            assert restored["origin"] == [status["origin"][0], 0], restored
        print(scale, before, larger, moved, flush=True)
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
    if [o["name"] for o in outputs] != ["HEADLESS-1"] or outputs[0]["current_mode"][
        "width"
    ] != 1920:
        raise SystemExit("requires isolated 1920x1440 HEADLESS-1")
    for factor in [1, 1.25, 1.5, 2]:
        check(args.binary.resolve(), args.manifest.resolve(), factor)

"""Private 1280x900 Sway. Use a portrait with expressions, >12 motions and 4 outfits."""

import argparse
import io
import json
import subprocess
import time
from pathlib import Path

from PIL import Image, ImageChops


def portrait():
    data = subprocess.check_output(["grim", "-g", "860,300 420x600", "-"])
    return Image.open(io.BytesIO(data)).convert("RGB")


def input_at(x, y, button=None, *, settle=0.32):
    def seat(command):
        subprocess.run(
            ["swaymsg", "seat seat0 cursor " + command],
            check=True,
            stdout=subprocess.DEVNULL,
        )

    seat(f"set {x} {y}")
    if button:
        time.sleep(0.06)
        seat(f"press button{button}")
        if button < 4:
            seat(f"release button{button}")
    time.sleep(settle)


def check(binary, manifest):
    def ctl(*args):
        return json.loads(
            subprocess.check_output([binary.with_name("moelandctl"), *args])
        )

    baseline = portrait()
    app = subprocess.Popen([binary, manifest])
    try:
        for _ in range(100):
            assert app.poll() is None
            time.sleep(0.1)
            if ImageChops.difference(portrait(), baseline).getbbox():
                break
        ctl("pause")
        commands = ctl("commands")

        def ids(kind):
            return [c["id"] for c in commands if c["kind"] == kind]

        outfit = ids("outfit")[3]
        expression = ids("expression")[0]
        motions = ids("motion")
        assert len(motions) > 12
        bare = ImageChops.difference(portrait(), baseline).convert("L")
        input_at(1070, 540, 3)
        start = ctl("status")
        x, y, w, h = start["menu"]
        assert start["canvas_origin"] == [860, 300]
        band = bare.crop((0, y - 300 - 16, 420, y - 300 + h + 16))
        edge = 860 + band.point(lambda p: 255 if p > 25 else 0).getbbox()[0]
        gap = edge - (x + w)
        assert 12 <= gap <= 20, (edge, x, w, gap)
        print("Panel distance from visible portrait:", gap)

        def at(dx, dy, button=None):
            input_at(x + dx, y + dy, button)
            status = ctl("status")
            assert status["canvas_origin"] == [860, 300]
            assert status["menu"] in (None, [x, y, w, h])
            return status

        at(144, 62, 1)

        def exposed():
            return portrait().crop((max(0, x + w - 860 + 4), 0, 420, 600))

        original = exposed()
        hover = at(193, 172)
        assert hover["preview"] == outfit and hover["selected"] == start["selected"], (
            hover
        )
        time.sleep(0.35)
        assert ImageChops.difference(exposed(), original).getbbox()
        # Cross the five-pixel gap between columns with playback paused.
        # A transient None here would show the committed outfit for a frame.
        input_at(x + 137, y + 172, settle=0.03)
        assert ctl("status")["preview"] == outfit
        input_at(x + 60, y + 172, settle=0)
        next_outfit = ids("outfit")[2]
        deadline = time.monotonic() + 1
        while True:
            state = ctl("status")
            assert state["selected"] == start["selected"] and state["paused"]
            if state["preview"] == next_outfit:
                break
            assert state["preview"] == outfit, state["preview"]
            assert time.monotonic() < deadline, "outfit switch did not fire"
            time.sleep(0.01)
        print("Paused outfit handoff across a gap passed")
        restored = at(60, 25)
        assert restored["preview"] is None and restored["elapsed"] == start["elapsed"]
        assert ImageChops.difference(exposed(), original).getbbox() is None
        applied = at(193, 172, 1)
        assert (
            applied["preview"] is None
            and outfit in applied["selected"]
            and applied["paused"]
        )
        assert ImageChops.difference(exposed(), original).getbbox()
        confirmed = exposed()
        assert at(60, 172)["preview"] == next_outfit
        assert at(60, 25)["preview"] is None
        assert ImageChops.difference(exposed(), confirmed).getbbox() is None
        at(225, 366, 1)
        at(42, 62, 1)
        selected = at(60, 134, 1)
        assert not selected["paused"] and {expression, outfit} <= set(
            selected["selected"]
        )

        # Converted portraits often replace all six gaze channels with
        # constants. Test the final eye values, not just the tracking layer.
        def eyes():
            return {p["id"]: p["value"] for p in ctl("parameters")}

        expressions = [c for c in commands if c["kind"] == "expression"]
        if (
            len(expressions) >= 3
            and {"ParamEyeBallX", "ParamEyeBallY"} <= eyes().keys()
        ):
            assert expressions[2]["id"] in at(60, 170, 1)["selected"]
            at(60, 25)
            top = eyes()
            at(110, 366)
            bottom = eyes()
            assert top["ParamEyeBallY"] > 0.1 and bottom["ParamEyeBallY"] < -0.1
            input_at(1260, 830)
            assert eyes()["ParamEyeBallX"] > 0.5
            at(261, 23, 1)
            input_at(200, 50)
            assert eyes()["ParamEyeBallX"] < -0.5
            input_at(1070, 540, 3)
            x, y, w, h = ctl("status")["menu"]
            print("Gaze on panel, outside portrait and after expression confirmed")
        at(91, 62, 1)
        assert at(60, 134)["preview"] == motions[0]
        scrolled = at(60, 134, 5)
        assert scrolled["zoom"] == 1 and scrolled["preview"] == motions[2], scrolled
        assert at(261, 23, 1)["menu"] is None
        input_at(1070, 540, 3)
        x, y, w, h = ctl("status")["menu"]
        assert at(60, 134)["preview"] == motions[2]
        assert at(60, 134, 1)["preview"] is None
        at(275, 328, 1)
        last_row = 134 + 5 * 36
        assert (
            at(193 if len(motions) % 2 == 0 else 60, last_row)["preview"] == motions[-1]
        )
        at(275, 120, 1)
        assert at(60, 134)["preview"] == motions[0]
        assert at(261, 23, 1)["menu"] is None
        print("Paused hover, pixel restoration, selection, scroll and reopen verified")
    finally:
        if app.poll() is None:
            app.terminate()
        app.wait(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/moeland"))
    args = parser.parse_args()
    outputs = json.loads(subprocess.check_output(["swaymsg", "-rt", "get_outputs"]))
    if [o["name"] for o in outputs] != ["HEADLESS-1"] or outputs[0]["rect"] != {
        "x": 0,
        "y": 0,
        "width": 1280,
        "height": 900,
    }:
        raise SystemExit("requires an isolated 1280x900 HEADLESS-1")
    check(args.binary.resolve(), args.manifest.resolve())

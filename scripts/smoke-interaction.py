"""Run in scripts/sway-test.sh with a portrait configured for touch reactions."""

import json
import subprocess
import sys
import time
from pathlib import Path


def check(binary, model):
    def ctl(*args):
        return json.loads(
            subprocess.check_output([binary.with_name("moelandctl"), *args])
        )

    def cursor(action):
        subprocess.run(
            ["swaymsg", "seat seat0 cursor " + action],
            check=True,
            stdout=subprocess.DEVNULL,
        )

    def move(x, y):
        cursor(f"set {x} {y}")
        time.sleep(0.055)

    def click(x, y, button=1):
        move(x, y)
        cursor(f"press button{button}")
        cursor(f"release button{button}")
        time.sleep(0.16)

    def status():
        return ctl("status")

    def wait_for(key, expected, timeout=4):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            current = status()
            if current[key] == expected:
                return current
            time.sleep(0.04)
        raise AssertionError((key, expected, current))

    app = subprocess.Popen([binary, model])
    try:
        time.sleep(1.2)
        assert app.poll() is None
        assert status()["canvas_origin"] == [860, 300]
        cmds = ctl("commands")
        expression = next(c["id"] for c in cmds if c["label"] == "平常")
        smile = next(c["id"] for c in cmds if c["label"].endswith("sample_喜00"))
        assert ctl("play", expression)
        assert ctl("play", "outfit/1")
        assert ctl("set", "ParamAngleX", "9")
        time.sleep(0.4)
        selected = status()["selected"]
        assert expression in selected and "outfit/1" in selected
        for y, zone in [(540, "body"), (432, "face"), (375, "head")]:
            move(1070, y)
            wait_for("contact", zone)
        for reaction in ["happy", "surprise", "annoyed"]:
            click(1070, 375)
            state = wait_for("reaction", reaction, 1)
            assert state["canvas_origin"] == [860, 300]
            assert state["selected"] == selected
        assert (
            next(p["value"] for p in ctl("parameters") if p["id"] == "ParamAngleX") == 9
        )
        wait_for("reaction", None)
        assert all(
            p["layers"]["interaction"] == p["layers"]["expression"]
            for p in ctl("parameters")
        )
        assert ctl("reset", "ParamAngleX")
        print("Head, face, body, rapid taps, locks and expression recovery passed")
        for _ in range(3):
            for dx in [-21, -12, 0, 12, 21, 12, 0, -12]:
                move(1070 + dx, 375)
        wait_for("reaction", "stroke")
        eye = next(p for p in ctl("parameters") if p["id"] == "ParamEyeOpen")
        assert eye["value"] < 0.1, eye
        mouth = next(p for p in ctl("parameters") if p["id"] == "ParamMouthType")
        assert mouth["value"] > 20, mouth
        move(560, 280)
        wait_for("reaction", None)
        assert status()["selected"] == selected
        assert ctl("pause")
        click(1070, 375)
        assert not status()["reaction"]
        assert ctl("resume")
        click(1070, 540, 3)
        x, y, _, _ = status()["menu"]
        click(x + 249, y + 62)
        click(x + 80, y + 204)
        click(x + 90, y + 134)
        assert not status()["interaction"]["idle"]
        click(x + 90, y + 134)
        assert status()["interaction"]["idle"]
        click(x + 249, y + 62)
        click(x + 80, y + 240)
        click(x + 90, y + 134)
        click(x + 80, y + 134)
        assert (
            status()["bindings"]["happy"]
            == cmds[[c["kind"] for c in cmds].index("expression")]["id"]
        )
        assert ctl("bind", "happy", smile)
        click(1070, 540, 3)
        click(1070, 375)
        wait_for("reaction", "happy")
        assert status()["selected"] == selected
        assert ctl("reload")
        assert status()["bindings"]["happy"] == smile
        assert ctl("bind", "happy", "default")
        assert "happy" not in status()["bindings"]
        print("Stroke, pause, settings, menu assignment and binding reset passed")
    finally:
        app.terminate()
        app.wait()


if __name__ == "__main__":
    check(Path(sys.argv[1]), Path(sys.argv[2]))

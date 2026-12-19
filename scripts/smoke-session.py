"""Exercise desktop session persistence on a private 1280x900 Sway output."""

import argparse
import json
import os
import subprocess as sp
import time
from contextlib import contextmanager
from pathlib import Path


def check(binary, library, primary, secondary):
    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    assert Path(os.environ["XDG_STATE_HOME"]) == runtime / "state"
    assert Path(os.environ["XDG_CONFIG_HOME"]) == runtime / "config"
    outputs = json.loads(sp.check_output(["swaymsg", "-rt", "get_outputs"]))
    assert [o["name"] for o in outputs] == ["HEADLESS-1"]
    config = runtime / "config/moeland/config.toml"
    config.parent.mkdir(parents=True)
    state = runtime / "state/moeland/session.json"
    defaults = f'library = "{library}"\nmodel = "{primary}"\npaused = true\n'
    config.write_text(defaults)

    def ctl(*args):
        return json.loads(
            sp.check_output([binary.with_name("moelandctl"), *args], timeout=10)
        )

    @contextmanager
    def run(*args):
        with sp.Popen([binary, *args]) as app:
            try:
                for _ in range(100):
                    assert app.poll() is None
                    if (runtime / "moeland.sock").exists():
                        break
                    time.sleep(0.05)
                yield ctl("status")
                ctl("quit")
                assert app.wait(timeout=5) == 0
            finally:
                if app.poll() is None:
                    app.terminate()

    def cursor(x, y, button=0):
        def seat(command):
            sp.run(
                ["swaymsg", "seat seat0 cursor " + command],
                check=True,
                stdout=sp.DEVNULL,
            )

        seat(f"set {x} {y}")
        if button:
            time.sleep(0.06)
            seat(f"press button{button}")
            seat(f"release button{button}")
        time.sleep(0.35)

    with run() as status:
        assert status["model"] == str(primary) and not status["selected"]
        assert status["pipewire"] is None
        cursor(1070, 540, 3)
        x, y, _, _ = ctl("status")["menu"]
        cursor(x + 144, y + 62, 1)
        cursor(x + 193, y + 172, 1)
        cursor(x + 60, y + 134)
        assert ctl("status")["preview"] == "outfit/0"
        assert ctl("status")["selected"] == ["outfit/3"]
    with run() as status:
        assert status["selected"] == ["outfit/3"] and status["preview"] is None
        ctl("play", "expression/0")
        ctl("interaction", "idle", "false")
        ctl("load", str(secondary.relative_to(library)))
        assert not ctl("status")["selected"]
        ctl("play", "expression/39")
        ctl("play", "outfit/5")
        ctl("place", "-70", "240", "5")
        ctl("play", next(c["id"] for c in ctl("commands") if c["kind"] == "motion"))
        ctl("hide")
        ctl("lock")
        time.sleep(0.5)
        assert json.loads(state.read_text())["screens"]["HEADLESS-1"]["steps"] == 5
    with run() as status:
        assert status["model"] == str(secondary) and status["selected"] == [
            "expression/39",
            "outfit/5",
        ]
        assert (
            not status["locked"]
            and not status["hidden"]
            and not status["interaction"]["idle"]
        )
        assert status["canvas_origin"] == [-70, 240] and status["zoom_steps"] == 5
        assert (
            next(p["value"] for p in ctl("parameters") if p["id"] == "ParamOutfit") == 5
        )
        ctl("stop", "expression")
        ctl("reload")
        assert ctl("status")["selected"] == ["outfit/5"]
        ctl("load", str(primary.relative_to(library)))
        assert ctl("status")["selected"] == ["expression/0", "outfit/3"]
        ctl("place", "22", "25", "1")
    saved = state.read_bytes()
    with run("--no-remember", secondary) as status:
        assert not status["selected"] and status["session"] is None
        ctl("play", "outfit/2")
    assert state.read_bytes() == saved
    with run(secondary) as status:
        assert status["selected"] == ["outfit/5"] and status["canvas_origin"] == [
            22,
            25,
        ]
    with run() as status:
        assert status["model"] == str(secondary)
    changed = json.loads(state.read_bytes())
    changed["looks"][str(secondary)]["outfit"]["label"] = "changed"
    state.write_text(json.dumps(changed))
    result = sp.run([binary], capture_output=True, timeout=10, check=False)
    assert result.returncode != 0 and b"saved outfit" in result.stderr
    with run(primary) as status:
        assert status["model"] == str(primary)
        result = sp.run(
            [
                binary.with_name("moelandctl"),
                "load",
                str(secondary.relative_to(library)),
            ],
            check=False,
            capture_output=True,
        )
        assert result.returncode != 0 and b"saved outfit" in result.stderr
        assert ctl("status")["model"] == str(primary)
    assert config.read_text() == defaults
    print(
        "Restart, model selection, per-model looks, desktop view, preview, reset, bypass and stale IDs passed"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("library", type=Path)
    parser.add_argument(
        "primary", type=Path, help="manifest with at least four outfits"
    )
    parser.add_argument(
        "secondary",
        type=Path,
        help="manifest with six outfits, 40 expressions and a motion",
    )
    args = parser.parse_args()
    library = args.library.resolve(strict=True)
    check(
        args.binary.resolve(strict=True),
        library,
        (library / args.primary).resolve(strict=True),
        (library / args.secondary).resolve(strict=True),
    )

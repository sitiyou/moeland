"""Run through scripts/sway-test.sh with a model with at least four outfits and obs-pwvideo."""

import json
import os
import subprocess as sp
import sys
import time
from contextlib import ExitStack
from pathlib import Path


def wait_for(fn):
    end = time.monotonic() + 6
    while time.monotonic() < end:
        result = fn()
        if result:
            return result
        time.sleep(0.05)
    raise AssertionError(f"timeout waiting for {fn}")


def check(binary, model, stack):
    def start(*args, **kwargs):
        proc = stack.enter_context(sp.Popen(args, **kwargs))
        stack.callback(proc.terminate)
        return proc

    def ctl(*args):
        return json.loads(sp.check_output([binary.with_name("moelandctl"), *args]))

    def cursor(x, y, button=0):
        def seat(command):
            sp.run(
                ["swaymsg", "seat seat0 cursor " + command],
                check=True,
                stdout=sp.DEVNULL,
            )

        seat(f"set {x} {y}")
        if button:
            time.sleep(0.05)
            seat(f"press button{button}")
            if button < 4:
                seat(f"release button{button}")
        time.sleep(0.32)

    runtime = Path(os.environ["XDG_RUNTIME_DIR"])
    outputs = json.loads(sp.check_output(["swaymsg", "-rt", "get_outputs"]))
    assert [o["name"] for o in outputs] == ["HEADLESS-1"]
    assert (runtime / "config.sway").exists()
    os.environ.update(
        XDG_STATE_HOME=str(runtime / "state"), XDG_CACHE_HOME=str(runtime / "cache")
    )
    for key in ["PIPEWIRE_REMOTE", "PIPEWIRE_RUNTIME_DIR"]:
        os.environ.pop(key, None)
    probe = runtime / "obs-probe"
    flags = sp.check_output(
        ["pkg-config", "--cflags", "--libs", "libobs", "wayland-client"], text=True
    )
    sp.run(
        [
            "cc",
            Path(__file__).with_name("obs-probe.c"),
            "-o",
            probe,
            *flags.split(),
            "-Wl,--no-as-needed",
            "-lGL",
            "-lEGL",
        ],
        check=True,
    )
    app = start(binary, model)
    wait_for(lambda: (runtime / "moeland.sock").exists())
    assert ctl("status")["pipewire"] is None
    assert (
        sp.run(
            [binary.with_name("moelandctl"), "pipewire", "on"], check=False
        ).returncode
        != 0
    )
    assert ctl("status")["pipewire"] is None
    assert ctl("status")["remembered_pipewire"] is None
    daemon = start("pipewire")
    wait_for(lambda: (runtime / "pipewire-0").exists())
    start("wireplumber", "-p", "policy")
    ctl("pause")
    time.sleep(0.6)
    cursor(1070, 540, 3)
    x, y, _, _ = ctl("status")["menu"]
    for dx, dy in [(249, 62), (80, 134), (80, 242)]:
        cursor(x + dx, y + dy, 1)
    node = ctl("status")["pipewire"]
    assert node["frames"] == 0 and not node["streaming"], node
    obs = start(
        probe,
        os.getenv("OBS_PWVIDEO_MODULE", "/usr/lib/obs-plugins/obs-pwvideo.so"),
        os.getenv("OBS_PWVIDEO_DATA", "/usr/share/obs/obs-plugins/obs-pwvideo"),
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        text=True,
    )

    def frame():
        obs.stdin.write("\n")
        obs.stdin.flush()
        line = obs.stdout.readline()
        assert line, obs.poll()
        return list(map(int, line.split()))

    def portrait():
        f = frame()
        if f[:2] == [768, 1080] and min(f[2:5]) > 1000:
            return f

    first = wait_for(portrait)
    print("OBS width, height, opaque, translucent, transparent, hash", first)
    assert ctl("status")["pipewire"]["streaming"]
    cursor(1070, 540, 3)
    x, y, _, _ = ctl("status")["menu"]
    cursor(x + 144, y + 62, 1)
    cursor(x + 193, y + 172)
    assert ctl("status")["preview"] == "outfit/3"
    assert frame() == first, "preview or menu leaked to OBS"
    cursor(x + 193, y + 172, 1)
    chosen = portrait()
    assert chosen and chosen != first
    cursor(x + 261, y + 23, 1)
    cursor(1070, 540, 4)
    assert ctl("status")["zoom"] > 1
    assert frame() == chosen, "desktop zoom changed OBS framing"
    ctl("place", "-120", "150", "7")
    time.sleep(0.35)
    state = ctl("status")
    assert state["canvas_origin"] == [-120, 150] and state["zoom_steps"] == 7
    assert frame() == chosen, "desktop clipping changed OBS framing"
    ctl("hide")
    wait_for(lambda: frame()[2:] == [0, 0, 768 * 1080, 0])
    ctl("show")
    wait_for(lambda: frame() == chosen)
    ctl("resume")
    wait_for(lambda: (f := portrait()) and f != chosen)
    ctl("pipewire", "off")
    assert ctl("status")["pipewire"] is None
    time.sleep(0.3)
    ctl("pipewire", "on")
    wait_for(lambda: ctl("status")["pipewire"]["frames"] > 5)
    wait_for(portrait)
    ctl("reload")
    wait_for(lambda: ctl("status")["pipewire"]["frames"] > 12)
    wait_for(portrait)
    obs.stdin.close()
    assert obs.wait(timeout=5) == 0
    wait_for(lambda: not ctl("status")["pipewire"]["streaming"])
    n = ctl("status")["pipewire"]["frames"]
    time.sleep(0.3)
    assert ctl("status")["pipewire"]["frames"] == n
    for enabled in [True, False, True]:
        if not enabled:
            ctl("pipewire", "off")
        elif ctl("status")["pipewire"] is None:
            ctl("pipewire", "on")
        ctl("quit")
        assert app.wait(timeout=5) == 0
        app = start(binary)
        wait_for(lambda: (runtime / "moeland.sock").exists())
        status = ctl("status")
        assert status["remembered_pipewire"] == enabled
        assert (status["pipewire"] is not None) == enabled
    daemon.terminate()
    wait_for(lambda: ctl("status")["pipewire_error"])
    assert ctl("status")["remembered_pipewire"]
    assert ctl("status")["pipewire"] is None
    ctl("quit")
    assert app.wait(timeout=5) == 0
    print("OBS preview isolation, zoom, hide, reconnect, reload and disconnect passed")


if __name__ == "__main__":
    with ExitStack() as stack:
        check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), stack)

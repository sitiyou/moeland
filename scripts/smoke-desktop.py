"""Check real IPC, a private StatusNotifierWatcher and two headless outputs."""

import argparse
import asyncio
import json
import os
import subprocess
from pathlib import Path

from dbus_next.aio import MessageBus
from dbus_next.constants import PropertyAccess
from dbus_next.service import ServiceInterface, dbus_property, method


class Watcher(ServiceInterface):
    def __init__(self):
        super().__init__("org.kde.StatusNotifierWatcher")
        self.ready = asyncio.get_running_loop().create_future()

    @dbus_property(access=PropertyAccess.READ)
    def IsStatusNotifierHostRegistered(self) -> "b":  # noqa: F821
        return True

    @method()
    def RegisterStatusNotifierItem(self, name: "s"):  # noqa: F821
        self.ready.set_result(name)


async def main(library, binary, models):
    cli = binary.with_name("moelandctl")

    def ctl(*args):
        return json.loads(subprocess.check_output([cli, *args], timeout=15))

    def sway(command):
        subprocess.run(["swaymsg", command], check=True)

    outputs = json.loads(
        await asyncio.to_thread(
            subprocess.check_output, ["swaymsg", "-t", "get_outputs", "-r"]
        )
    )
    assert {o["name"] for o in outputs} == {"HEADLESS-1", "HEADLESS-2"}
    assert os.environ["XDG_CONFIG_HOME"] == os.environ["XDG_RUNTIME_DIR"] + "/config"
    bus = await MessageBus().connect()
    watcher = Watcher()
    bus.export("/StatusNotifierWatcher", watcher)
    await bus.request_name("org.kde.StatusNotifierWatcher")
    config = Path(os.environ["XDG_CONFIG_HOME"]) / "moeland"
    config.mkdir(parents=True)
    model = models[0]
    (config / "config.toml").write_text(
        f'library = "{library}"\nmodel = "{model}"\noutput = "HEADLESS-1"\ntray = true\n'
    )
    proc = await asyncio.create_subprocess_exec(binary)
    try:
        address = await asyncio.wait_for(watcher.ready, timeout=12)
        print("tray", address, flush=True)
        xml = await bus.introspect(address, "/StatusNotifierItem")
        tray = bus.get_proxy_object(address, "/StatusNotifierItem", xml).get_interface(
            "org.kde.StatusNotifierItem"
        )
        await asyncio.sleep(0.3)
        status = await asyncio.to_thread(ctl, "status")
        assert status["indexed"] == len(list(library.rglob("*.model3.json")))
        print("initial", status, flush=True)
        assert ctl("refresh") == status["indexed"]
        assert ctl("status")["model"] == str(model)
        assert str(model.relative_to(library)) in ctl("list", model.name)
        for args in [
            ["output", "does-not-exist"],
            ["set", "unknown", "1"],
            ["load", "../bad"],
        ]:
            assert (
                await asyncio.to_thread(
                    subprocess.run, [cli, *args], check=False, capture_output=True
                )
            ).returncode != 0
        ctl("lock")
        ctl("hide")
        snapshot = ctl("status")
        assert snapshot["hidden"] and snapshot["locked"]
        await asyncio.sleep(0.4)
        assert ctl("status")["elapsed"] == snapshot["elapsed"]
        await tray.call_activate(0, 0)
        assert not ctl("status")["hidden"] and not ctl("status")["locked"]
        ctl("pause")
        ctl("set", "ParamAngleX", "10")
        ctl("output", "HEADLESS-2")
        assert ctl("status")["output"] == "HEADLESS-2"
        sway("output HEADLESS-2 unplug")
        await asyncio.sleep(0.4)
        state = ctl("status")
        assert (
            state["output"] == "HEADLESS-1" and state["migration"] and state["paused"]
        )
        assert any(
            p["id"] == "ParamAngleX" and p["value"] == 10 and p["pinned"]
            for p in ctl("parameters")
        )
        sway("create_output")
        await asyncio.sleep(0.3)
        assert len(ctl("outputs")) == 2
        for manifest in models:
            model_id = str(manifest.relative_to(library))
            labels = json.loads(manifest.read_bytes())["Waifuland"]["Outfits"]
            assert labels, f"no outfits in {model_id}"
            assert ctl("list", model_id) == [model_id]
            ctl("load", model_id)
            choices = [c for c in ctl("commands") if c["kind"] == "outfit"]
            assert [c["label"] for c in choices] == labels
            for index, choice in enumerate(choices):
                ctl("play", choice["id"])
                assert any(
                    p["id"] == "ParamOutfit" and p["value"] == index
                    for p in ctl("parameters")
                )
            ctl("stop", "outfit")
            assert any(
                p["id"] == "ParamOutfit" and p["value"] == 0 for p in ctl("parameters")
            )
        ctl("quit")
        assert await asyncio.wait_for(proc.wait(), timeout=10) == 0
        print("Tray activation, IPC, hotplug, selection and wardrobe passed")
    finally:
        if proc.returncode is None:
            proc.terminate()
            await asyncio.wait_for(proc.wait(), timeout=5)
        bus.disconnect()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("library", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/moeland"))
    parser.add_argument(
        "models",
        nargs="+",
        type=Path,
        help="wardrobe manifests relative to the library",
    )
    args = parser.parse_args()
    library = args.library.resolve(strict=True)
    models = [(library / path).resolve(strict=True) for path in args.models]
    asyncio.run(main(library, args.binary.resolve(), models))

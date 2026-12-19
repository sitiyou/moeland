# <img src="web/bunny.svg" width="44" alt=""> moeland

**An interactive Live2D companion for your Wayland desktop.**

Bring a favorite character along while you work. They follow your pointer, react to a tap on the cheek, and settle back into the expression you picked. Drag them to the edge of the screen and keep working through the transparent space around them.

You can also bring your companion into OBS as a transparent video source or [try them in a browser](#try-it-in-a-browser).

![A companion in pink pajamas beside the moeland model picker on the left, with the same character appearing independently in the OBS preview on the right.](docs/images/moeland-obs.webp)

## Meet your companion

| Try this | What happens |
| --- | --- |
| Sweep the pointer back and forth over their head | Give them a head pat without holding a button. |
| Tap their head, cheek, or body | Get a different reaction for each spot. Try a few quick taps in a row. |
| Drag and release | They lean into the movement and spring back. Part of the character can sit offscreen. |
| Scroll over the character | Zoom in up to 10×. Click the percentage in the menu to reset. |
| Right-click and hover over an expression, motion, or outfit | See it on the character. Move away to cancel or click to keep it. |

Reactions and outfits depend on the model. Model names and labels appear as supplied by the creator. Open **More → Interaction settings** to turn individual gestures on or off and choose how active your companion is. Under **Customize interactions**, you can give a gesture a specific expression or motion.

## Install with Cargo

On Linux, install the Wayland desktop companion (`moeland`) and its command-line controller (`moelandctl`) together from GitHub.

```sh
cargo install --locked --git https://github.com/sitiyou/moeland.git moeland
```

Make sure Cargo's binary directory (usually `~/.cargo/bin`) is on your `PATH`. Run the same command again to update.

<details>
<summary>Build and desktop requirements</summary>

- Rust 1.97 or newer, pkg-config, libclang, and development files for Wayland and PipeWire 1.2 or newer
- A Vulkan driver and Fontconfig for model labels
- A Wayland compositor with wlr-layer-shell, viewporter, fractional-scale, wl_output v4, wl_shm, and wl_subcompositor

Pointer tracking across the whole display uses Wayland cursor position events. moeland never requests screen images for gaze tracking. On compositors without those events, tracking is limited to the character and menu.

</details>

## Start on Wayland

Bring a trusted Live2D model folder. Keep the `.model3.json` file, its `.moc3`, textures, and other referenced files together. No models are bundled.

Put each character folder in `$XDG_DATA_HOME/moeland/models` (normally `~/.local/share/moeland/models`), then run `moeland`. To open a specific model, pass its manifest path.

```sh
moeland "/path/to/character.model3.json"
```

On first launch without a path, moeland opens the first manifest sorted by relative path. Run `moeland` again to resume where you left off. moeland remembers each character's outfit and expression, plus placement and zoom per display. Pass `--no-remember` to skip reading and writing the session for one run.

Open **Models** in the right-click menu, hover over a portrait for a full preview, then click to switch. To use an existing library elsewhere, set `library` in [the desktop configuration](docs/desktop.md#set-up-a-library).

If you hide the character or enable click-through, run `moelandctl restore` to bring them back.

### Convert E-mote PSB to MOC3

[psb2moc3](https://github.com/sitiyou/psb2moc3) converts supported E-mote PSB v2–v4 models to Cubism MOC3 v5. For a standalone file named `character.psb`, install [uv](https://docs.astral.sh/uv/) and run these commands from the folder containing the file.

```sh
uvx --python 3.15 --from git+https://github.com/sitiyou/psb2moc3.git \
  psb2moc3 convert character.psb --out out/character
moeland --no-remember out/character/character.model3.json
```

To keep the character, copy the entire `out/character` folder into your model library. For models split across several files or outfits, see the [psb2moc3 guide](https://github.com/sitiyou/psb2moc3#readme) (in Chinese).

## Stream with OBS

1. Install [obs-pwvideo](https://github.com/hoshinolina/obs-pwvideo) for OBS.
2. Run `moelandctl pipewire on` while moeland is running.
3. In OBS, add a **PipeWire Video** source and select **moeland**.

Your audience sees the character with a transparent background. You can move or zoom the desktop companion without changing the shot. Menus and outfit previews stay off the video feed.

Output is off on first launch. After that, moeland remembers your last choice. While it's on, other authorized clients in the same PipeWire session can read the feed. Run `moelandctl pipewire off` to stop sharing.

## Try it in a browser

From a local checkout of this repository, build the WebAssembly demo with Rust and serve it locally with Python 3.

```sh
rustup target add wasm32-unknown-unknown
./scripts/build-web.sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory web
```

Open the [demo](http://127.0.0.1:8080/) in a WebGPU browser. Choose **Open model folder** and select a folder containing one `.model3.json`. The demo reads the files locally. Open **Performance** to try expressions and gestures, or use the [parameter editor](http://127.0.0.1:8080/editor.html) to explore individual controls.

## For developers

From the repository root, run `cargo install --locked --path crates/wayland` to install both desktop tools from your checkout. To build them in `target/release/` without installing, run `cargo build --release --locked --bins`.

moeland is written in Rust. Embed a character in your own canvas with `Moeland.create` for WebGPU or `Moeland.createWebGL` for WebGL 2. The demo uses WebGPU. Use trusted models only, as malformed MOC3 files can crash the parser.

[Desktop settings and commands](docs/desktop.md) · [Embedding and API](docs/api.md) · [Testing](docs/validation.md) · [Design](docs/design.md) · [Roadmap](docs/plan.md)

## Credits

- [Waifuland](https://github.com/shinkuan/Waifuland) by shinkuan inspired moeland’s Wayland overlay and desktop controls.
- [Ayagami](https://github.com/AyagamiDev/ayagami) by Hoshino Lina and contributors powers model rendering and physics on both Wayland and the web.

# <img src="web/bunny.svg" width="44" alt=""> moeland

**An interactive Live2D companion for your Wayland desktop.**

Bring a favorite character along while you work. They follow your pointer, react to a tap on the cheek, and settle back into the expression you picked. Drag them to the edge of the screen and keep working through the transparent space around them.

You can also bring your companion into OBS as a transparent video source or [try them in a browser](#try-it-in-a-browser).

## Meet your companion

| Try this | What happens |
| --- | --- |
| Sweep the pointer back and forth over their head | Give them a head pat without holding a button. |
| Tap their head, cheek, or body | Get a different reaction for each spot. Try a few quick taps in a row. |
| Drag and release | They lean into the movement and spring back. Part of the character can sit offscreen. |
| Scroll over the character | Zoom in up to 10×. Click the percentage in the menu to reset. |
| Right-click and hover over an expression, motion, or outfit | See it on the character. Move away to cancel or click to keep it. |

Reactions and outfits depend on the model. Open **More → Interaction settings** (更多 → 互动设置) to turn individual gestures on or off and choose how active your companion is. Under **Customize interactions** (自定义互动), you can give a gesture a specific expression or motion.

## Start on Wayland

Bring a trusted Live2D model folder. Keep the `.model3.json` file, its `.moc3`, textures, and other referenced files together. No models are bundled.

From the repository root, build both desktop tools and replace the example path with your model's manifest.

```sh
cargo build --release --locked --bins
./target/release/moeland "/path/to/character.model3.json"
```

<details>
<summary>Build and desktop requirements</summary>

- Rust 1.97 or newer, pkg-config, libclang, and development files for Wayland and PipeWire 1.2 or newer
- A Vulkan driver, Fontconfig, and a font covering Chinese and Japanese menu text
- A Wayland compositor with wlr-layer-shell, viewporter, fractional-scale, wl_output v4, wl_shm, and wl_subcompositor

Pointer tracking across the whole display uses Wayland cursor position events. moeland never requests screen images for gaze tracking. On compositors without those events, tracking is limited to the character and menu.

</details>

Run `./target/release/moeland` again to resume where you left off. moeland remembers each character's outfit and expression, plus placement and zoom per display. Pass `--no-remember` to skip reading and writing the session for one run.

To switch between characters, set `library` to the absolute path of their parent folder in `$XDG_CONFIG_HOME/moeland/config.toml` (normally `~/.config/moeland/config.toml`). Open **Models** (模型) in the right-click menu, hover over a portrait for a full preview, then click to switch. The starting model must be inside the library.

If you hide the character or enable click-through, run `./target/release/moelandctl restore` to bring them back.

## Stream with OBS

1. Install [obs-pwvideo](https://github.com/hoshinolina/obs-pwvideo) for OBS.
2. Run `./target/release/moelandctl pipewire on` while moeland is running.
3. In OBS, add a **PipeWire Video** source and select **moeland**.

Your audience sees the character with a transparent background. You can move or zoom the desktop companion without changing the shot. Menus and outfit previews stay off the video feed.

Output is off on first launch. After that, moeland remembers your last choice. While it's on, other authorized clients in the same PipeWire session can read the feed. Run `./target/release/moelandctl pipewire off` to stop sharing.

## Try it in a browser

Build the WebAssembly demo with Rust and serve it locally with Python 3.

```sh
rustup target add wasm32-unknown-unknown
./scripts/build-web.sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory web
```

Open the [demo](http://127.0.0.1:8080/) in a WebGPU browser. Choose **Open model folder** (打开模型文件夹) and select a folder containing one `.model3.json`. The demo reads the files locally. Open **Performance** (演出) to try expressions and gestures, or use the [parameter editor](http://127.0.0.1:8080/editor.html) to explore individual controls.

## For developers

moeland uses Rust and [Ayagami](https://github.com/AyagamiDev/ayagami) to drive and render models. Embed a character in your own canvas with `Moeland.create` for WebGPU or `Moeland.createWebGL` for WebGL 2. The demo uses WebGPU. Use trusted models only, as malformed MOC3 files can crash the parser.

Further documentation is in Chinese.

[Desktop settings and commands](docs/desktop.md) · [Embedding and API](docs/api.md) · [Testing](docs/validation.md) · [Design](docs/design.md) · [Roadmap](docs/plan.md)

# Architecture and API

## Who owns a frame?

A web page may host several characters. The page owns routing, components, file permissions and scheduling. The desktop app owns its layer, pointer and Wayland connection. Both hosts share the same rendering and animation code.

| Component | Responsibility | Host contract |
|---|---|---|
| `moeland-scene` | Manifests, MOC3, textures, parameters, camera, transparent drawing and mesh bounds | Accepts bytes and wgpu objects. The caller owns the target texture and encoder. |
| `moeland-viewer` | GPU setup, surface, zoom, optional egui menu and submission | Accepts a surface, size and host capabilities. The host runs the event loop. |
| `moeland` | Wayland connection, layer-shell, files, input regions and shutdown | Only this component needs Wayland handles. |
| `moeland-web` | wasm-bindgen exports, canvas and JS type conversions | JS decides when to load, render and release. |
| `web/` | Example pages, file picker, DOM controls, events and resize observers | Replace with your own frontend. |

### Implementation choices

- The Rust 2024 workspace pins Ayagami and ayagami-render 0.2.0 and egui and egui-wgpu 0.35.0. Model and UI rendering share a wgpu 29 device. Check `cargo tree -d` and test both hosts before upgrading.
- The desktop uses wayland-client and wayland-protocols-wlr to bind [layer-shell](https://wayland.app/protocols/wlr-layer-shell-unstable-v1). It commits an empty surface, waits for and acknowledges configure, then creates the Vulkan swap chain. Native handles stay at the desktop boundary. Release the GPU surface before its Wayland objects. The event loop polls the Wayland connection and Unix socket with rustix.
- egui draws a UI pass on the same target. The app needs no GTK, external menu or WebView. The renderer depends on winit transitively, but moeland runs its own event loop.
- The desktop requires Vulkan. On the web, call `Moeland.create` for WebGPU or `Moeland.createWebGL` with the same arguments for WebGL 2. Both use RGBA8/BGRA8 Unorm. WebGL 2 uses the canvas context’s alpha settings. Creation errors reach the caller. To switch backends, explicitly request the other one on a fresh canvas.
- [Ayagami](https://github.com/AyagamiDev/ayagami#status) drives the model, rendering and physics. The scene layer blends motions, expressions and parts.

## Rust

If you already own a wgpu render loop, use `moeland-scene` directly. Call `references(manifest_bytes)?` for an ordered list of paths. The first is the MOC file, followed by textures in index order. The host reads the bytes.

```rust
use moeland_scene::{ModelData, Scene};

let mut scene = Scene::new(&device, &queue, ModelData {
    bundle: None, // Geometry and textures only.
    moc: &moc_bytes,
    textures: &texture_files,
})?;

scene.set_parameter("ParamAngleX", 12.0)?;
scene.encode(&mut encoder, &target_texture, 1.0)?;
queue.submit([encoder.finish()]);
```

- `Scene::new` decodes and uploads synchronously. It borrows source bytes only during construction. Use the same device and queue for creation, encoding and submission.
- `encode` clears a single-sample color target and draws the model on transparency. For composition, draw into a separate texture first. Mask preparation can update resources through the queue. Submit the encoded work before reusing the scene.
- `encode_camera` accepts a `Camera`. Each component of `extent` is the ratio of full canvas size to target size. `offset` measures displacement of the canvas center from the target center in target widths and heights. Right and down are positive. Zoom preserves aspect ratio.
- After drawing, `mesh_bounds` approximates the current pose in target pixels from the top left. It ignores masks and texture transparency.
- `Viewer::new` includes presentation. The host selects `can_quit` and `builtin_menu`. Submit and present with `draw(&mut controls)` or `draw_with_camera(&mut controls, Some(camera))`. Invalid sizes, missing references, unknown parameters, missing capabilities and frame acquisition failures propagate to the caller.

## Web embedding

```js
import init, { Moeland, references } from "./pkg/moeland_web.js";

await init();
// The host supplies read(path), returning Promise<Uint8Array> for a validated relative path.
const [moc, ...textures] = await Promise.all(references(manifestBytes).map(name => read(name)));
const player = await Moeland.create(canvas, moc, textures, false);
player.draw();

// In a DOM control handler
player.setParameter("ParamAngleX", 12);
player.draw();

// On unmount, cancel callbacks and remove listeners first.
player.free();
```

Pass `true` as the fourth argument for the built-in menu. Convert input to canvas-local CSS pixels. Call `menu(x, y)` on right-click, `pointer(x, y)` on movement, `pointer(x, y, true)` on press, `pointer(x, y, false)` on release and `scroll(up)` on wheel input. Use `modelPoint(x, y)` for model coordinates.

Call `resize(width, height, devicePixelRatio)` with logical dimensions. The backing buffer rounds to physical pixels. Call `draw()` after input or resize. Several updates can share one frame. Use `checkDevice()` after submission to check for a reported device loss.

Handle promise rejections, thrown JS errors and asynchronous device errors. The example `modelHost` cancels stale requests and replaces the active model only once a new scene is ready on the same device. Recovery recreates the instance and restores pinned parameters and pause state. The API is still evolving.

## Parameters and timing

| Rust | JS | Behavior |
|---|---|---|
| `scene.pose().parameters()` | `player.parameters()` | Model order, with id, min, max, default, value and pinned. JS receives a snapshot. |
| `scene.set_parameter(id, value)` | `player.setParameter(id, value)` | Pin a parameter. Unknown IDs, nonfinite values and out-of-range values return an error without changing the pose. |
| `scene.pose_mut().reset_parameter(id)` | `player.resetParameter(id)` | Unpin and restore the default. Automatic updates resume on the next tick. |
| `pose.look_at(x, y)` | `player.lookAt(x, y)` | Target in [−1, 1]. Right and up are positive. (0, 0) centers the gaze. |
| `pose.set_paused(true)` | `player.paused = true` | Freeze the clock and automatic changes. Editing and zoom remain available. |
| `pose.advance(dt)` | `player.advance(dt)` | Accept finite nonnegative seconds, advance up to 0.1 seconds per call and report changes. |
| `pose.needs_tick()` | `player.needsTick` | Whether the host should schedule another tick. |
| `pose.elapsed()` | `player.elapsed` | Seconds advanced for this instance. |

Use `preview(id)` to try a command and `preview()` to cancel. Both report whether the preview changed. `choose(id)` commits at priority 1 and ends the preview. `clearChoice(kind)` resets that category. Draw after either operation. `selected` returns committed IDs only.

Previews share textures and curves with the main pose and maintain their own clock, playback and physics. A preview can play while the main pose is paused. `needsTick` and `advance(seconds)` account for both poses. `elapsed` and `parameters()` describe the main pose.

The caller owns the clock. Wayland uses a monotonic clock with `wl_surface.frame`. The demo uses `requestAnimationFrame`. Reset the time origin after pausing or hiding. Advancing alone submits no GPU work. Draw when the pose changes, after manual edits, on resize and after menu input. For CPU-only sampling, build a pose with `Pose::from_model` as in [check-poses](../crates/scene/examples/check-poses.rs).

### Gaze and automatic motion

Convert downward-positive pixel Y to upward-positive gaze Y. Wayland uses logical output coordinates relative to the character canvas center, including beyond the canvas. With local input only, leaving the input region preserves the last target. The web demo recenters when the pointer leaves the preview area. Both panels allow gaze tracking during menu input.

`Scene::look_at` updates both poses. Exponential smoothing applies to 65% of available head travel, 25% of body travel and the full eye range in each direction. Recognized parameters include `ParamAngleX/Y`, `ParamBodyAngleX/Y`, `ParamEyeBallX/Y`, `ParamEyeOpen`, `ParamEyeLOpen`, `ParamEyeROpen` and `ParamBreath`. Blinks interpolate positive eye openness toward zero, preserving closed and special eye poses. Blinks and breathing are procedural.

The [demo](../web/app.js) advances time and uses the shared menu. The [editor](../web/editor.js) uses DOM controls with time stopped for isolated parameter edits.

## Assets and playback

`companions(manifestBytes)` returns sorted, deduplicated references to physics3, motion3, exp3, pose3 and optional MoelandInteraction files. Pass the manifest bytes first, then companion bytes in that order, as `ModelData.bundle` in Rust, argument five of `create` or argument three of `replace` in JS. Omit the bundle for MOC and textures alone.

Missing files, malformed data, illegal paths, invalid physics vertices and unsupported physics channels reject the load. Inspect `warnings()` for unbound motion or expression targets.

```js
const { moc, textures, bundle } = await readModel(files);
const player = await Moeland.create(canvas, moc, textures, false, bundle);
const action = player.commands().find(c => c.kind === "motion");
if (action) player.play(action.id, 1);
// Advance and draw on the host clock.
player.stop("motion");
```

- Command IDs are scoped to the manifest and use its groups and indices. Examples include `motion/Emote/0`, `expression/0` and `outfit/0`. Priorities are unsigned. Lower priorities on the same layer fail and equal priorities can interrupt. A repeated motion restarts. Reselecting an expression preserves its blend. `stop` accepts `motion`, `expression` or `outfit`.
- The 1/120-second sampling order is tracking and periodic animation, motions, expressions and outfits, temporary interaction, physics, then pinned values. Pinned parameters also supply physics input. The web panel and `parameters().map(p => p.layers)` expose values after each layer. Audio and game scripting are outside the player.
- Motion tracks support linear, cubic Bézier, stepped and inverse stepped segments. Fade precedence is curve, manifest, file, then 0.2 seconds. `Meta.Loop` controls looping.
- Expressions support Add, Multiply and Overwrite. Static X/Y overwrites on eyes, head and body define the neutral pose. Gaze interpolates toward the directional bound with the original fade weight. Positive eye openness still allows blinking. Add and Multiply each apply once to live values.
- Exclusive parts use an approximate hide-then-show transition and synchronize linked parts. Outfits use integer slots directly to avoid flashing intermediate outfits.
- Ayagami compatible physics accepts X and Angle inputs and Angle outputs. See [validation](validation.md) for measurements and unbound tracks.

## Interaction API

The desktop and demo enable gestures by default. Embedders opt in with `Pose::enable_interactions` or the JS API. A fixed seed and input sequence give repeatable behavior. The parameter editor keeps gestures off.

```js
player.enableInteractions({ activity: 2, idle: true, touch: true,
  stroke: true, drag: true, gaze: true }, 42);
player.lookAtPixel(x, y);
player.contact("hover", x, y);
player.contact("tap", x, y);
player.bindReaction("happy", "expression/0");
player.bindReaction("happy");
```

- Use CSS pixels from the canvas top left. Send `press` to check a hit and `hover` for unpressed movement. After crossing the drag threshold send `contact("drag", dx, dy)` with deltas. Send `tap` on release without a drag, `release` to end a gesture and `leave` on exit. `resetPosition()` recenters. Use `interactionPanel(open)` for custom panels and wake the clock and redraw as needed.
- `reaction` reports the temporary response. `layers.interaction` records its effect. Changing web models resets bindings. The demo keeps these in memory.
- `FileReferences.MoelandInteraction` names a JSON file. Its `labels` object maps command IDs to model-supplied display names. `reactions` maps [events](desktop.md#interaction-settings) to nonempty arrays of motion or expression IDs. `eyes` lists parameter IDs used to locate the eyes. A declared file is required and follows the same path checks as other assets. Without it, the player can use native head, face and body hit areas, matching Tap motion groups or procedural responses.
- Declared meshes take priority. Elsewhere the player estimates head and cheek regions using eye geometry in the current pose, or proportions of visible meshes when eye geometry is unavailable. Desktop input first passes through the alpha mask. Web triangle hits may include transparent edges.
- If idle animation is enabled and `motion/Idle/0` loops, the player continuously samples its `ParamIdle` parameter curves, such as ears and tails. Gaze, breathing and part opacity retain their usual controls. Disabling idle animation, opening the panel or playing a motion manually suspends this sampling.
- Temporary reactions drive face, head and body parameters without moving the stage, changing outfits or switching parts. Responses last up to three seconds, idle clips up to six. Looping tracks play once for a reaction. Manual playback can play the complete motion.

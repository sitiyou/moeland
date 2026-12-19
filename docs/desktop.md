# Wayland desktop guide

Build the desktop tools from the repository root with `cargo build --release --locked --bins`. Run `target/release/moeland` and control it with `target/release/moelandctl`. The examples below assume both are on your PATH.

## Set up a library

Put trusted model folders under `$XDG_DATA_HOME/moeland/models`. When `XDG_DATA_HOME` is empty or unset, the directory is `~/.local/share/moeland/models`. Run `moeland` to browse this library. The app creates the directory if missing and reports its path if no manifests are found. The root may be a symlink to a shared library. The index scans subdirectories and skips symlinks within the library. Run `moelandctl refresh` after adding or removing models.

To use another library or choose a starting character, create `$XDG_CONFIG_HOME/moeland/config.toml` (usually `~/.config/moeland/config.toml`). Both settings are optional. Use absolute paths. The TOML reader does not expand shell variables.

```toml
library = "/path/to/models"
model = "/path/to/models/Sample/Sample.model3.json"
paused = false
locked = false
local_gaze = false
cursor_units = "auto"
tray = false
remember = true
# output = "OUTPUT-NAME"
# font = "/path/to/font.ttf"
```

Startup uses the command-line manifest, then the remembered selection, then the configured `model`. If none is set, moeland opens the first manifest sorted by relative path. A missing or invalid selection produces an error.

An explicit `library` restricts selection to its index. Without that setting, opening a standalone model outside the default library with `moeland /path/to/character.model3.json` browses its containing folder. To return to the full library, open a manifest inside it.

The interface is in English. For model labels, moeland uses a font selected by `fc-match` or the first face in the configured font file. Choose a font covering the characters in your models. Invalid configuration, indexing and loading errors are reported on startup.

Set `tray = true` to use a session D-Bus StatusNotifierWatcher. Activate the tray icon to show the character, unlock input and bring the canvas back onscreen. The tray menu also controls playback and visibility.

## Session memory

The desktop saves `$XDG_STATE_HOME/moeland/session.json` (usually `~/.local/state/moeland/session.json`). Check `session` in `moelandctl status` for the actual path. The app leaves the configuration and model assets untouched.

- Each canonical manifest path has its own confirmed expression and outfit. Both the menu and `moelandctl play` save choices. **Reset** or `moelandctl stop` clears the corresponding choice. Previews, reactions, motions, pause, visibility, click-through and pinned parameters stay local to the running instance.
- Position and zoom are stored per display name. Switching characters keeps the current framing. Changes are written about 250 ms after a drag or wheel sequence and on normal exit. An explicit `output` takes priority over the last display. If the saved display is missing, moeland reports the move to an available one.
- Manually changed interaction settings and OBS output preferences take precedence over configuration defaults. Reaction bindings live separately in `bindings.json`.

Set `remember = false` at the top level to disable session reads and writes. For one run, use `moeland --no-remember /path/to/other.model3.json`. To clear saved state, quit and move `session.json` aside. If a new export changes the label associated with a saved command ID, loading reports the mismatch. Use `--no-remember` while inspecting the session.

## Transparent video for OBS

1. Right-click the character and choose **More → Desktop → Start OBS output**, or run `moelandctl pipewire on`.
2. Install [obs-pwvideo](https://github.com/hoshinolina/obs-pwvideo) in OBS, add **PipeWire Video** and choose **moeland** under **Source**. Window capture lists ordinary windows and may omit the overlay.
3. Position and crop the source in OBS. Capturing the whole desktop as well can show the character twice. Use the game window as the background source to avoid duplication.
4. Select **Stop OBS output** or run `moelandctl pipewire off` to remove the node.

OBS receives the complete model canvas, including its original padding. Gaze, physics, motions and confirmed looks share the desktop pose. Desktop movement, zoom, menus, thumbnails and hover previews stay out of the shot. Pause holds the frame. Hiding makes it transparent until restored. Switching models or displays keeps the node.

Output is initially off. With session memory enabled, an explicit choice persists across launches, including after a client disconnect, connection failure or service interruption. A `remembered_pipewire` value of `null` in `moelandctl status` means the configuration still applies.

```toml
[pipewire]
enabled = false
width = 768
height = 1080
fps = 30
```

Each dimension must be 64–4096 pixels with at most 8,294,400 pixels in total. The target rate is 1–60 fps. Frames use premultiplied RGBA8. With subscribers, the app renders a separate frame on demand, reads it asynchronously into shared memory and reuses static frames. Higher resolution and frame rate cost GPU and memory bandwidth. Buffers are released after the last subscriber leaves.

The node advertises `Stream/Output/Video` and `Production`. Other authorized clients in the same PipeWire session can read it without a desktop screencast prompt. The `pipewire` status field is `null` while off. Otherwise it contains the node ID, dimensions, target rate, `streaming` flag and queued `frames` count. Without a receiver, `streaming` is false. Registration errors return directly. Service loss stops output and records `pipewire_error`. Enable output again after service recovery.

## Interaction settings

Use **More → Interaction settings** or `moelandctl interaction`. Changes persist across characters and, with session memory, across restarts. Place these defaults at the end of your configuration.

```toml
[interaction]
idle = true
touch = true
stroke = true
drag = true
gaze = true
activity = 2 # 1 Quiet, 2 Natural, 3 Lively
```

Disabling **Drag and bounce** keeps movement available. Turning off **Follow pointer** ends the output cursor session. Opening the panel or manually playing a motion suspends new reactions. To end a looping motion, select **Moves → Reset**.

Under **More → Customize interactions**, choose an event, preview a motion or expression and click to bind it. **Automatic** clears the binding. The configuration directory’s `bindings.json` uses each manifest’s real path. Motion IDs depend on manifest groups and ordering. If a replacement model invalidates a binding, the error names the file, event and command. Remove or reassign that entry.

```sh
moelandctl interaction activity 1
moelandctl commands
moelandctl bind happy expression/0
moelandctl bind happy default
moelandctl status
```

| Event | Trigger | Event | Trigger |
|---|---|---|---|
| `happy` | Head tap | `stroke` | Head pat |
| `shy` | Cheek tap | `curious` | Face hover |
| `nod` | Body tap | `surprise` | Repeated taps |
| `annoyed` | Continued taps | `greet` | Return after an absence |
| `idle` | Idle time | `dizzy` | Circles |

Status reports the hovered region as `contact`, the temporary response as `reaction` and manual choices as `selected`.

## Zoom, dragging and click-through

Scroll over the character to zoom or over the open menu to browse. The plus and minus buttons use the same steps, about 10% per step up to 10×. The first reverse step zooms out immediately. Click the percentage to reset.

Zoom centers on the canvas. At the default edge position, it expands inward. After a deliberate drag beyond the display, zoom can extend beyond the same edge. Drag to pan an oversized canvas. Below 100%, only the camera changes. Menu text keeps its size.

An open hand marks draggable areas, a closed hand indicates a drag, and a pointing hand marks buttons. Transparent areas pass cursor control to the app below. The compositor supplies cursor theme and size. If `wp_cursor_shape_manager_v1` is unavailable, startup reports this and input remains usable.

Drag part of the character beyond any edge. On release, transparent regions pass clicks through again. If almost no clickable area remains, the app moves the character just far enough to grab again. Use `moelandctl restore` to recover the canvas. Oversized dimensions are recentered at the existing zoom.

### Move the panel

Right-click to toggle the panel or use its close button. Automatic placement prefers the right side, with about 16 logical pixels between the panel and the visible silhouette. The gap shrinks near an edge. If the 288-pixel panel cannot fit on the right, it tries the left, then the side with more space. Ties favor the right. Animation, outfit changes and previews keep the panel steady.

- Drag the character to move both. The panel stops at the screen edge. In automatic mode it stays on the same side until release or zoom.
- Drag the title to set a manual offset relative to the canvas center. At the screen edge, the panel temporarily clamps its position. Reopening preserves the offset. Switching or reloading models, rebuilding the layer and restarting reset it.
- Double-click the title to restore automatic placement. If the panel overlaps the character, the panel receives input first.

The transparent input surface is anchored to all four edges with exclusive zone −1. Viewporter stretches one transparent pixel across the whole output, including reserved areas. The input region follows the visible character and menu. During a drag it expands to the output. On release the subsurface position and input region update together.

### Gaze tracking

The default [Wayland cursor session](https://wayland.app/protocols/ext-image-copy-capture-v1#ext_image_copy_capture_cursor_session_v1) reports `position` on the active output. Gaze and circle gestures use those coordinates across transparent areas. Clicks, drags and menus use `wl_pointer`. moeland requests no screen or cursor images and uses no compositor IPC. Click-through keeps gaze active. Hiding ends the session.

Tracking continues in menus, during previews and after choosing an expression. The canvas center restores the expression’s neutral gaze, head and body angles. Travel depends on the range remaining in each direction. Automatic blinking preserves closed eyes. Dragging the title keeps tracking live. Dragging the character holds the current gaze. Pause freezes the main pose and parameter locks always take priority.

| `moelandctl status` gaze value | Meaning |
|---|---|
| `output` | The current output has supplied pointer coordinates. |
| `waiting` | The pointer is on another display or no coordinates have arrived. |
| `inactive` | The character is hidden or no pointer device is present. |
| `local` | Only input-region coordinates are available. The last direction is held on leave. |

Missing cursor interfaces produce a startup notice. Set `local_gaze = true` to limit tracking to local input and skip binding capture-related interfaces.

With `cursor_units = "auto"`, coordinates initially use buffer pixels. On scaled outputs, matching local pointer events calibrate the units on entry. Compositors reporting logical pixels can show a temporary offset before calibration. Set `"logical"` or `"pixels"` to force units. Status reports the current `cursor_units` or `null` when the session is unavailable.

Some compositors report coordinates only on refresh. After 100 ms without rendering while gaze is active, the parent marks one logical pixel for update. At rest this can wake the compositor up to ten times a second without redrawing the character. Pause, hide or disable output tracking to stop these updates.

### Canvas and buffer size

Character and menu share a subsurface. A drag with the panel open temporarily uses an output-sized buffer to avoid repeated allocations. On release it shrinks to the visible region. Each buffer dimension stays within the output. An oversized canvas keeps its full aspect ratio in projection. Panning changes the camera offset and `wp_viewport` crops any remaining overhang.

In `moelandctl status`, `canvas` and `canvas_origin` describe the full canvas. `logical` and `origin` describe the viewport. These use logical pixels and origins may be negative. `buffer` gives the scaled physical size.

## Choosing commands and models

**Faces**, **Moves** and **Outfits** list up to 12 items per page. Scroll by row or drag the scrollbar. Clicking keeps the panel open and highlights the selection. Reopening remembers the last category and scroll position.

Hover for 180 ms to start a preview. Move between outfits to try the next one after 80 ms without flashing the confirmed look. Leaving the outfit buttons for 120 ms restores the last confirmed outfit. Other previews end on pointer leave. Clicking continues a motion already in preview. While paused, previews still work, selecting a motion samples its midpoint and choosing an expression skips the fade. **Reset** clears one category. Status includes `selected` for confirmed choices, `preview` for the temporary command ID and `menu` for logical bounds `[x, y, width, height]`. Inactive previews and closed menus report `null`.

Models with `Waifuland.Outfits` and `ParamOutfit` can change outfits in place. **Reset** selects the first outfit. Use `moelandctl commands` to inspect labels and IDs, `moelandctl play outfit/1` for the second outfit and `moelandctl stop outfit` to reset.

**Models** shows six cards at once. **Locate** jumps to the current character. Hover to see the name and full initial pose. Clicking loads the model, keeping desktop placement and zoom, restoring its confirmed outfit and expression and restarting playback. Use the CLI for full paths when names are clipped.

Ayagami renders the default pose with transparent margins trimmed. Only visible cards queue work, one model at a time. PNG files live under `$XDG_CACHE_HOME/moeland/previews` (usually `~/.cache/moeland/previews`). Refresh invalidates entries when the manifest changes or an asset’s size or modification time changes. Preview failures appear on the card with details in the terminal. You can delete the cache after quitting.

## Command line

```sh
ctl=target/release/moelandctl
"$ctl" status
"$ctl" list 'Sample'
"$ctl" load 'Sample/Sample.model3.json'
"$ctl" commands
"$ctl" play motion/Idle/0 1
"$ctl" stop motion
"$ctl" lock
"$ctl" hide
"$ctl" restore
```

| Command | Effect |
|---|---|
| `status`, `parameters`, `commands` | Inspect display, warnings, pause, performance, parameter layers and available commands. |
| `list [query]`, `refresh` | Search relative paths or reindex. A failed refresh preserves the index. |
| `load path`, `reload` | Load a listed ID or rebuild the current model. The scene changes only after successful creation. |
| `pipewire on`, `pipewire off` | Publish or stop the OBS source. |
| `place X Y ZOOM_STEPS` | Restore `canvas_origin` and `zoom_steps`, including partial overhang, without moving the pointer or changing OBS framing. |
| `outputs`, `output name` | List displays or move to a named display. |
| `play ID [priority]`, `stop kind` | Play a motion, expression or outfit or reset a category. Default priority is 1. |
| `set ID value`, `reset ID` | Pin or release a parameter. |
| `pause`, `resume` | Stop or resume the clock. |
| `show`, `hide`, `lock`, `unlock` | Change visibility or click-through. |
| `restore`, `quit` | Show, unlock and recover placement, or exit. |

One instance runs per `XDG_RUNTIME_DIR`. A local client sends a newline-terminated JSON array of strings such as `["play","motion/Idle/0","1"]` to `moeland.sock`. The server returns an object containing `ok` or `error`. The CLI exits nonzero on failure. The desktop checks its recovery socket before locking or hiding. The socket and paths are intended for local applications running as the same user.

Each instance has one active output. Use **More → Displays** to switch. The app rebuilds the layer while retaining pose, parameter locks and timing. Previously used displays restore their own placement and zoom. A new display starts at the lower right at the current zoom. Unplugging the active display moves the character to the first connected output and reports the reason in logs and `status.migration`. Losing every output exits with an error. Surface errors trigger reconfiguration. Device loss or failed reconfiguration allows one rebuild before reporting further failures.

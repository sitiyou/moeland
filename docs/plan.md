# moeland milestones

The desktop companion and browser embed share model parameters and playback behavior. Each host owns its controls and event loop. The following milestones have passed their acceptance checks on both hosts. See [validation results](validation.md) for measurements, limitations and reproduction steps.

## M0 · Render on both hosts

- [x] Create a Rust workspace and commit the dependency lockfile. Keep models and build outputs outside Git.
- [x] Render the same MOC3 and textures through Ayagami into a host-supplied wgpu target.
- [x] Support transparent Wayland presentation, approximate click-through, context menus, zoom and quit. Provide a WebGPU canvas, local folder selection, an optional menu and TypeScript declarations.
- [x] Verify relative paths, texture order, aspect ratio, menu edges and wheel reversal. Compare rendered pixels and controls in isolated Sway and Chromium sessions.

Each instance owns one pose and clock. In the two-canvas test, a JavaScript change to `ParamAngleX` visibly changed the second canvas with its menu disabled. The first kept rendering after the second was released. Testing covered Sway, Hyprland and Chromium. A successful still frame establishes only that pose.

## M1 · Embedding and controls

- [x] Expose snapshots with ID, range, default, current value and lock state. Separate editing, camera zoom and menu actions. Supply a DOM parameter editor.
- [x] Map logical coordinates to buffer pixels with device pixel ratio, fractional scaling and viewporter. Invert the camera for input and keep the menu at a constant logical size.
- [x] Bound drags per output, compare mesh bounds with asynchronous alpha masks and include menu rectangles in the input region. Record missed clicks, blocked clicks and GPU waits.
- [x] Reject oversized textures and invalid references. Handle overlapping loads, cancellation, surface loss and device errors. Report whether the host should retry or select another model.

Checks cover two independent canvases, 100%, 125%, 150% and 200% scaling, all four corners, small windows and return from offscreen suspension. Menu and drag input stay separate. A static character can stop drawing while the [transparent parent tracks the pointer](desktop.md#gaze-tracking).

## M2 · Parameters and timing

- [x] Compare deterministic samples at 30, 60 and 120 Hz, including pauses, resumes and long frames.
- [x] Drive gaze, blinks and breathing within the model’s declared ranges. Positive Y means up. Wayland supplies output coordinates through a cursor session. The web host supplies canvas coordinates.
- [x] Connect Ayagami physics and define the order of tracking, animation, expression and physics. Inspect values after each layer.

Replay the same clock and pointer trace on both hosts. Measure hair, clothing and body displacement and settling time. Resume without applying the entire hidden interval to physics.

## M3 · Motions, expressions and outfits

- [x] Parse motion3, exp3 and pose3 data. Handle curves, loops, priority, visibility, mutually exclusive parts and fades. Distinguish missing assets from unsupported features.
- [x] Expose stable command IDs independent of labels. Show outfit selection for models that declare `Waifuland.Outfits` and `ParamOutfit`.
- [x] Separate discrete choices from continuous fades. Verify interruptions, repeated selections, expression retention during outfit changes and exclusive parts.

Tests cover ordinary, masked, converted and multi-outfit models. Sample the first, middle and final frames and both sides of each switch. Keep parameter traces, regional pixel differences and reasons for approximations.

## M4 · Desktop experience and web distribution

- [x] Support multiple outputs, hotplug, click-through, tray recovery, TOML configuration, a Unix socket and `moelandctl`. Check recovery before hiding. Keep local files, tray and IPC in the desktop host.
- [x] Test indexing and search with 921 models, including long Unicode names. Load textures on demand and keep valid selections after refresh. Count manifest reads, GPU loads, rendered frames and timing checks separately.
- [x] Ship ES modules, type declarations and framework-free examples. Test repeated mounting, replacement and disposal. Measure time to first display, download size, decode memory and GPU usage.
- [x] Record hardware, pixel dimensions, idle power, switching latency and frame-time percentiles on the desktop and in the browser.

## Acceptance notes

The CPU audit sampled 33,065 parameters across 921 MOC3 files for 4.5 seconds each without an out-of-range value. This does not establish pixel accuracy against the original artwork.

Desktop checks use a virtual pointer and screenshots inside isolated Sway. The harness gets panel coordinates from `moelandctl status`. In the original browser run, headless Chromium failed to create shared images and left a blank canvas even though the zoom indicator changed. Headed Chromium with Vulkan inside Sway passed the pixel checks. See the [desktop guide](desktop.md) and [test commands](validation.md).

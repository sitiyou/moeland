# Validation and regression tests

## Running the checks

These notes use aliases for the test models. Substitute your own paths for the library, manifests and devices. No models are bundled. Pixel and pointer tests depend on the artwork, layout and available parameters. Run virtual pointer tests inside the isolated compositor only.

```bash
cargo fmt --all --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --locked -p moeland-web --target wasm32-unknown-unknown -- -D warnings
cargo run --locked -p moeland-scene --example check-poses -- /path/to/models/*/*.moc3
./scripts/build-web.sh
uv run --no-project --with playwright --with pillow python scripts/smoke-web.py /path/to/model-folder
```

`check-poses` reads MOC3 files, checks parameter IDs, defaults and ranges, then takes 45 samples spaced 0.1 seconds apart. It loads no textures and cannot establish visual accuracy.

Use headed Chromium with a clearly visible character and empty space near the bottom right. Specify a browser with `--chromium` and pass launch flags with `--flag=…`. For gaze tests, use a model with a neutral expression in slot 2 (zero-based) and eye movement in both directions. Add `--parameter ParamAngleX` if a value of 20 visibly changes the model. This also tests an independent canvas, manual control, pause, disposal and editor reset.

The build script installs the wasm-bindgen CLI version in Cargo.lock and writes JS, WASM and type declarations to `web/pkg/`. Development requires no Node installation. The optional `./scripts/package-web.sh` checks declarations with tsc and runs npm pack into `target/dist/`.

## Session persistence

Pass the library followed by two relative manifests. The first needs at least four outfits, an expression and a clickable canvas center. The second needs six outfits, 40 expressions and a motion.

```bash
cargo build --release --locked --bins
scripts/sway-test.sh python scripts/smoke-session.py target/release/moeland /path/to/models A/A.model3.json B/B.model3.json
```

A private 1280 × 900 Sway session with isolated runtime, configuration and state directories switched between Model01 and Model04. The test selected an outfit in the menu and quit while hovering over another. On restart it checked the confirmed outfit, separate expressions, partial overhang, zoom and interaction options. It also verified resets, transient motion and visibility, explicit path priority, a read-only session bypass and rejection of stale ID/label pairs without replacing the current scene.

## PipeWire and OBS

The December 15, 2026 run used isolated Sway, PipeWire 1.6.12 and WirePlumber. libobs 33.0.3 loaded obs-pwvideo 0.2.4 and sampled the plugin’s RGBA output on the OBS graphics thread. Coverage included unavailable services, menu visibility, transparent and translucent regions, pause, outfit preview and confirmation, zoom, overhang, hiding, reconnect, reload, stopping frames on disconnect and service termination.

Output was initially off. Three restarts restored on, off and on. A service interruption preserved the choice. The same plugin also received a transparent feed from Model04 in a desktop session.

Use a C compiler, development libraries for libobs, OpenGL and Wayland, PipeWire, WirePlumber and obs-pwvideo. Set `OBS_PWVIDEO_MODULE` and `OBS_PWVIDEO_DATA` to override plugin paths. The test intentionally triggers two PipeWire errors for missing and disconnected services. The model needs at least four outfits.

```bash
cargo build --release --locked --bins
scripts/sway-test.sh python scripts/smoke-pipewire.py target/release/moeland "/path/to/models/A/A.model3.json"
```

## Character libraries

Grouping 347 individual exports by character produced 28 models. SetA contained 13 characters and 97 outfit or pose combinations, SetB had 9 and 39, and SetC had 6 and 25. Including SetD’s 46 characters and Sample gave 75 manifests. All passed Vulkan first-frame and time-step consistency checks. SetC Model09 and Sample retained the source warnings listed below.

In a private dual-output Sway session, `smoke-desktop.py` verified the 75 entries and exercised 82 outfit slots across six models before restoring defaults. Two outfits were also switched in place on the desktop.

### Library previews

Supply a library with multiple pages of previews. The initial model needs all three performance categories and clickable artwork near the upper center.

```bash
cargo build --release --locked --bins
scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-library.py --binary target/release/moeland /path/to/models A/A.model3.json
```

On December 15, 2026 the test followed a symlink to the library and loaded all 75 models on a 1280 × 900 output. With the main character paused, it checked every preview, compared the three overlapping cards after each scroll and tested hover, locate, refresh and selection. The first pass created 75 PNGs totaling about 3.9 MiB. A second pass left their sizes and modification times unchanged. Mixed-case search, reload and failure without losing selection also passed. The harness saves a sample to `target/library-demo.png` on sufficiently long lists.

### Earlier SetD consolidation

On December 14, 2026 the split SetD exports became 46 character directories with 158 looks. The other 348 models remained. All 394 manifests passed loading, visible first-frame and timing checks. The 921-manifest results below predate consolidation.

The dual-output test checked that Model05 and Model06 each had one searchable manifest, played all 15 and 22 outfits respectively, verified `ParamOutfit` and restored defaults. A manual check of `outfit/19` on Model06 confirmed the skirt and feet were visible. Slot numbers depend on manifest order.

## Transparency and input regions

The December 14, 2026 Vulkan audit used RADV at 420 × 600, scale 1 and default pose. All 921 manifests were readable, all 921 GPU scenes loaded and every first frame contained visible pixels. The per-pixel reference threshold was alpha > 20/255. False hits are weighted by transparent pixels and misses by visible pixels.

| Region | Transparent pixels intercepted | Visible pixels missed | Mean rectangles |
|---|---:|---:|---:|
| Mesh bounds | 26.845% | 0% | 41.8 |
| One sample per 2 × 2 logical pixels | 0.355% | 0.687% | 255.5 |

Median load time was 23.56 ms and P95 was 62.04 ms. The audit waited for the entire frame and mask, including full readback, with a median of 0.297 ms and P95 of 0.406 ms. With video off, the desktop asynchronously reads only the packed mask and retains the previous result until ready. Menu rectangles are added separately. Fast motion, thin lines and translucent edges can still produce misses. A nonempty frame does not establish fidelity to the original.

```bash
cargo build --release --locked --example audit
RAYON_NUM_THREADS=4 target/release/examples/audit /path/to/models/*/*.model3.json > target/gpu-audit.jsonl
```

## Input and scaling

On December 15, 2026 the 1920 × 1440 Sway checks covered 100%, 125%, 150% and 200% output scaling. A virtual pointer dragged the title while verifying the character stayed fixed. Character drags tested panel following, screen edges, regrabbing, manual offset restoration and double-click reset. Crossing the screen center deferred side changes until release. Zoom and close buttons verified hit coordinates after remeasurement.

Sway HEADLESS-1 and headed Chromium at 828 × 720 and 340 × 600 used the same portrait. Tests measured visible bounds, a 190 × 80 logical-pixel drag, zoom and menu placement at all four corners.

```bash
cargo build --locked
cargo build --locked --example drag-test
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-wayland.py /path/to/model.model3.json
uv run --no-project --with playwright --with pillow python scripts/smoke-scale.py /path/to/model-directory
```

### Performance panel

At 161% zoom in a 1280 × 1000 session, SetA Model01’s canvas started at (−186, −16) and the skirt ended at x = 344. Silhouette-based placement moved the panel from x = 498 to x = 360, reducing the gap from 154 to 16 logical pixels. The picker test allows small differences from mask sampling and translucent edges and checks that previews keep the panel steady.

SetA Model02 had 24 expressions, 89 motions and 10 outfits. The test covered paused outfit preview, pixel restoration on leave, selection, expression changes, row scrolling and restoration of the motion list position. The desktop and browser tests now also cross the gap between two outfit buttons while paused, check that the previous preview stays visible until the next one takes over, and compare the restored image with the last confirmed outfit. The browser test also checks reset and narrow-screen panel placement.

```bash
scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-picker.py /path/to/model.model3.json
```

### Drag regression

On isolated Hyprland 0.57.2 at 1280 × 720, the virtual pointer moved left 38 and up 16 logical pixels five times. Moving the input layer used to shift local coordinates and yield only 76 × 32 pixels of travel. A stationary input surface moved the character origin from (860, 120) to (670, 40). Reversal, a 300-pixel step and movement after release were also checked. Corresponding paused 420 × 600 crops were identical.

Hyprland and Sway tests dragged to all four corners, released, regrabbed and returned to the start. Near the lower right, the pointer stopped eight pixels from the bottom and opened and closed the panel without moving the character. Sway tested right-clicking transparent areas and the new menu location at four scales. Unit tests include transparent margins, overhang during zoom and extreme drags.

### Cursor shapes

The Hyprland test used a paused Sample, a virtual pointer and `grim -c`. Wayland requests showed `grab` on hover, `grabbing` during a drag, `pointer` on actions and `default` on blank menu space. Leaving stopped requests and reentry used the new `wl_pointer.enter` serial. Sway checked the same transitions and reentry after click-through. Unit tests cover paused menus near edges, submenu transitions and hover clearing.

### Cropping and aspect ratio

Dragging a paused Sample to (430, 472) on 1280 × 720 left only 248 rows of the 420 × 600 canvas visible. Coordinate and click assertions had passed even when the whole character was squeezed into those rows. Explicit cropping made them identical to the original top 248 rows.

Set `MOELAND_TEST_FRAMES` to a temporary directory for `smoke-wayland.py` captures before dragging, at corners, along the bottom, after release and after returning. Integer scales require exact pixel matches. Fractional scales allow interpolation at neighboring pixels. The mean per-channel error outside the 3 × 3 neighborhood color range must be below 0.5 on a 255-point scale.

### Desktop zoom

In a 1920 × 1440 Sway session, Sample reached 10× with a virtual canvas of 4200 × 6000 and a render buffer bounded by the output. Two more zoom-in steps followed by one reverse step gave about 985%. Returning to 100% restored position and bounds.

At 10× a drag 120 right and 80 up produced mean per-channel error below 0.001 across corresponding 1600 × 1200 regions. Regrabbing and returning gave identical pixels. Chromium checked the cap, immediate reversal and reset. SetA Model02 passed overhang and menu tests at all four scales. A 41-pixel reserved top panel at 100% left placement unchanged.

### Gaze tracking

In 1280 × 900 Sway, Model01’s neutral expression used to leave the final `ParamEyeBallX` at zero while the tracking layer moved from −0.956 to +0.902 between (200, 50) and (1260, 830). The final value now follows the same range. The picker test checks eye values over the panel, in transparent regions and after closing. The browser test compares left and right previews from the same frozen pose and checks restoration on cancellation.

The trace covered 24 expressions each on Model01 and Model02 and seven on Sample. All 55 responded in both directions on head and eye X/Y. Checks included neutral orientation, eyelids, brows, mouth shape and preservation of zero or negative special eye values during blinks.

At 125% scale, isolated Hyprland 0.57.2 reported logical coordinates and Sway reported buffer pixels. Local events calibrated the units. With physics and periodic parameters held still, the character submission count stayed fixed for one second. One-pixel updates on the parent allowed tracking to resume on the other side.

At four Sway scales, `ParamAngleY` tracked vertical motion and reversal outside the portrait and `ParamAngleX` kept changing beyond the canvas. Right-clicking empty space passed through. On Hyprland, restricting the input region generated `wl_pointer.leave` while the cursor session continued reporting positions. A full input region delivered ordinary motion but blocked underlying clicks. Protocol traces showed only an output source and cursor session with no image session or frames. Sway confirmed destruction on hide, recreation on show and no capture bindings with `local_gaze = true`.

```bash
cargo build --locked --bins --example drag-test
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-wayland.py "/path/to/models/B/"*.model3.json
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-zoom.py "/path/to/models/Sample/Sample.model3.json"
```

## Animation and assets

On December 14, 2026 an AMD GPU with Mesa 26.3.1 and RADV passed all 921 manifest, GPU, nonempty frame and timing tests with animation bundles. The timing check replayed identical gaze and motion input for two seconds at 30 and 120 Hz, comparing parameters and part opacity every 1/30 second with tolerance 0.0001. There were 905 models with physics, 57,817 motion entries, 10,722 expression entries and 48 outfits, counting repeated references.

Unbound targets are reported through `warnings`. Other channels keep playing.

| Model | Motion | Warning |
|---|---|---|
| SetC Model09, six outfits | `motions/02y.motion3.json` | PartOpacity refers to a missing part. |
| Sample | `motion/motion10.motion3.json` | EyeBlink and LipSync lack parameter groups. |

Sample, SetC Model08-04, SetA Model02-01 and SetD Model05 outfit 01 supplied 12, 63, 87 and 50 motions with 18, 17, 4 and 16 clipped meshes respectively. Samples covered the pre-switch frame, first frame, midpoint and one step before and after the end. Logs include parameters, parts and counts of pixels with RGBA differences above two in a 3 × 3 grid. All 212 motions showed changes including procedural animation and physics. There was no frame-by-frame reference for exact fidelity.

```bash
MOELAND_AUDIT_MOTIONS=1 target/release/examples/audit /path/to/*.model3.json >target/motions.jsonl
cargo build --release --locked --example trace
target/release/examples/trace /path/to/model.model3.json >target/trace.jsonl
uv run --no-project --with playwright python scripts/smoke-playback.py /path/to/model-directory
```

A 360-frame trace at 60 Hz started at (0.9, 0.65), reversed after 0.5 seconds and centered at one second. Native and WASM maximum absolute parameter differences were 4.5e-7, 5.8e-6 and 4.8e-6 for Model08-04, Model05 and Model02-01. Tests covered pinned values and pause across recovery, cancellation, stale requests, continued use after failure, repeated replacement and three mount/dispose cycles. All seven wardrobe slots were checked against `ParamOutfit` and other channels.

For Model08-04, peak-to-peak amplitude spans the full trace in model units. Settling time begins at recentering and ends when values remain within 1% of that amplitude around the final value.

| Parameter | Region | Peak-to-peak | Settling time |
|---|---|---:|---:|
| ParamHairFront | Bangs | 0.6580 | 2.000 s |
| ParamA | Hem | 0.5601 | 1.483 s |
| ParamBustX | Horizontal body movement | 0.3688 | 1.883 s |
| ParamBustY | Vertical body movement | 0.2673 | 1.883 s |

## Desktop and web baseline

The December 14, 2026 measurements used the same AMD GPU and SetA Model02-01 with one 4096 × 4096 RGBA texture (64 MiB decoded). The native release ran with click-through on Hyprland. Headed Chromium 159 used Wayland, WebGPU and Vulkan in isolated Sway. These numbers describe one run and are unsuitable as cross-device thresholds.

| Metric | Wayland Vulkan | Chromium WebGPU |
|---|---:|---:|
| Animation buffer | 420 × 600 | 420 × 600 |
| First frame | 142.0 ms | 203.3 ms |
| Four reloads of the same model | 56.5–62.5 ms | 118.7–125.2 ms |
| Frame interval P50 / P95 / P99 | 9.87 / 10.33 / 10.66 ms | 16.4 / 16.6 / 17.3 ms |
| Median board power, idle / paused | 37 / 36 W | 36 / 34 W |
| Additional board VRAM while paused | 537.4 MiB | 113.3 MiB |

Native first-frame timing ended at submission and reload timing at scene replacement. The run recorded 190 submission intervals. Browser timing began at file selection and ended two animation callbacks after drawing, excluding download, WASM initialization and browser startup. It recorded 90 callback intervals. Screenshots checked actual output separately. The clocks and refresh rates differed.

Power used 12 hwmon samples 250 ms apart. VRAM used the difference between two `mem_info_vram_used` readings, after four native reloads or the first browser load on a 742 × 531 preview page. Driver caches, other windows and board-wide fluctuations prevent isolating process power or diagnosing leaks from these numbers. Native VmHWM was 239,416 KiB. WASM linear memory rose from about 2.9 MiB to a high-water mark of 168.4 MiB including parsing, texture copies and allocator reserves, excluding JS heap and VRAM.

At that revision WASM measured 6,174,494 bytes raw, 2,159,625 with gzip -9 and 1,818,079 with Brotli quality 9. The npm archive with host and types was about 2.2 MB. Switching models took hundreds of milliseconds. Evaluate worker decoding before caching multiple decoded models for frequent switches. This baseline predates WebGL 2.

## Integration checks

Dual-output Sway covered indexing 921 entries, long Unicode searches, invalid commands, refresh, stopping the clock when hidden, tray activation, display switching, hotplug, pinned parameters and seven outfits. An isolated StatusNotifierWatcher registered the tray and invoked Activate. While paused, `wl_surface.frame` stayed at 167 requests for 550 ms and increased to 222 after resuming.

Browser checks included suspending offscreen, resuming with a zero time step, pausing submissions, retaining the scene on corrupt PNG input and recovering after deliberate GPUDevice destruction. The desktop test rebuilt a real layer and migrated state without injecting a hardware fault. Only use trusted models.

```bash
cargo build --locked --bins --example drag-test
cargo build --release --locked --bins --examples
./scripts/package-web.sh
models="/path/to/models"
sample="$models/A"
# List the wardrobe manifests after the library. The first must support ParamAngleX.
MOELAND_OUTPUTS=2 scripts/sway-test.sh uv run --no-project --python 3.12 --with dbus-next python scripts/smoke-desktop.py --binary target/release/moeland "$models" A/A.model3.json B/B.model3.json
MOELAND_MODE=1920x1440 scripts/sway-test.sh uv run --no-project --with pillow python scripts/smoke-wayland.py "$sample"/*.model3.json
flags=(--flag=--ozone-platform=wayland --flag=--enable-unsafe-webgpu --flag=--enable-features=Vulkan --flag=--use-angle=vulkan --flag=--disable-vulkan-surface)
for suite in web scale playback; do
  scripts/sway-test.sh uv run --no-project --with playwright --with pillow python "scripts/smoke-$suite.py" "$sample" "${flags[@]}"
done
```

The browser flags above are for isolated local tests. The desktop baseline briefly displays the selected character and exits. Verify the DRM path for the GPU first. For browser measurements add `--browser` and the relevant flags.

```bash
python scripts/baseline.py "$sample" /sys/class/drm/cardN/device
```

## Direct interaction

```bash
cargo build --locked --release --bins --example audit
MOELAND_AUDIT_INTERACTION=1 target/release/examples/audit /path/to/models/*/*.model3.json >target/interaction-audit.jsonl
scripts/sway-test.sh python scripts/smoke-interaction.py target/release/moeland "/path/to/models/A/A.model3.json"
```

The audit samples opaque positions at ten-pixel intervals, compares mesh hits at 1× and 3× and compares GPU output with and without a reaction at the same time. Arrays are ordered by head, face and body. All 75 models supplied samples for each region. All 225 reactions changed pixels at 0.4 seconds and returned to the base expression’s interaction values by 3.6 seconds. This does not assess emotional fit.

The isolated Sway gesture fixture requires three expressions, two outfits, a motion, working head, face and body zones and a head-pat reaction with eye and mouth controls. It checks repeated taps, stroking, locks, expression and outfit restoration, pause, menu assignments and reload. Browser tests add canvas taps, dragging and recentering.

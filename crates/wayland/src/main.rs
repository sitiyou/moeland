#![recursion_limit = "256"]
mod bindings;
mod crop;
mod cursor;
mod desktop;
mod library;
mod placement;
mod session;
mod thumbnails;
mod touch;
mod tracking;
mod tray;
mod video;
use anyhow::{Context, Result, ensure};
use crop::Crop;
use cursor::{CursorManager, Pointer};
use desktop::Desktop;
use ksni::blocking::TrayMethods;
use moeland::ModelFiles;
use moeland::ipc::Server;
use moeland_viewer::{Capabilities, Controls, Viewer, Viewport};
use placement::{Hit, Placement};
use raw_window_handle::{WaylandDisplayHandle, WaylandWindowHandle};
use rustix::event::{PollFd, PollFlags, poll};
use std::{os::fd::AsFd, path::PathBuf, ptr::NonNull, time::Instant};
use wayland_client::protocol::wl_output;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_subcompositor, wl_subsurface, wl_surface,
    },
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1 as scale_manager, wp_fractional_scale_v1 as scale,
    },
    viewporter::client::{wp_viewport, wp_viewporter},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

const SIZE: [u32; 2] = [420, 600];

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut arg = args.next();
    let transient = arg.as_deref() == Some(std::ffi::OsStr::new("--no-remember"));
    if transient {
        arg = args.next();
    }
    ensure!(args.next().is_none(), "expected one model path");
    if arg.as_deref() == Some(std::ffi::OsStr::new("--help")) {
        println!(
            "moeland [--no-remember] [model.model3.json]
Default library: $XDG_DATA_HOME/moeland/models (~/.local/share/moeland/models)
Configuration:   $XDG_CONFIG_HOME/moeland/config.toml (~/.config/moeland/config.toml)
Use moelandctl --help for control and recovery."
        );
        return Ok(());
    }
    let mut config = library::Config::read()?;
    let server = Server::new()?;
    let session = session::Session::open(!transient && config.remember.unwrap_or(true))?;
    if let Some(settings) = session.interaction() {
        config.interaction.validate()?;
        config.interaction = settings;
    }
    let path = arg
        .map(PathBuf::from)
        .or_else(|| session.model())
        .or_else(|| config.model.clone());
    let mut desktop = Desktop::new(config, path, session)?;
    if desktop.locked {
        server.available()?;
    }
    let _tray = if desktop.config.tray {
        Some(tray::Bunny.spawn().context("starting StatusNotifierItem")?)
    } else {
        None
    };
    while run(&mut desktop, &server)? {}
    Ok(())
}

fn run(desktop: &mut Desktop, server: &Server) -> Result<bool> {
    let assets = ModelFiles::read(&desktop.path)?;
    let conn = Connection::connect_to_env().context("connecting to Wayland")?;
    let (globals, mut queue) = registry_queue_init::<App>(&conn)?;
    let qh = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 4..=4, ())?;
    let shell: shell::ZwlrLayerShellV1 = globals
        .bind(&qh, 1..=4, ())
        .context("wlr-layer-shell required")?;
    let _seat: wl_seat::WlSeat = globals
        .bind(&qh, 5..=8, ())
        .context("Wayland seat required")?;
    let viewporter: wp_viewporter::WpViewporter = globals
        .bind(&qh, 1..=1, ())
        .context("wp_viewporter required")?;
    let scales: scale_manager::WpFractionalScaleManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .context("wp_fractional_scale_v1 required")?;
    let mut app = App {
        cursors: cursor::bind(&globals, &qh)?,
        scale: 1.,
        ..Default::default()
    };
    for g in globals.contents().clone_list() {
        if g.interface == "wl_output" {
            app.bind_output(globals.registry(), g.name, g.version, &qh);
        }
    }
    queue.roundtrip(&mut app)?;
    ensure!(
        app.outputs.values().all(|(_, name)| !name.is_empty()),
        "wl_output v4 names required"
    );
    if desktop.output.is_none()
        && let Some(saved) = desktop.session.output()
    {
        if app.outputs.values().any(|(_, name)| name == saved) {
            desktop.output = Some(saved.to_owned());
        } else {
            let reason =
                format!("previous display {saved} unavailable, moving to first connected output");
            eprintln!("{reason}");
            desktop.migration = Some(reason);
        }
    }
    let (&id, (output, name)) = app
        .outputs
        .iter()
        .find(|(_, (_, name))| desktop.output.as_ref().is_none_or(|o| o == name))
        .context("requested output not available")?;
    let screen = name.clone();
    desktop.output = Some(screen.clone());
    app.active = id;
    if !desktop.config.local_gaze {
        app.tracking =
            tracking::OutputCursor::bind(&globals, output, desktop.config.cursor_units, &qh)?;
    }
    let subcompositor: wl_subcompositor::WlSubcompositor = globals
        .bind(&qh, 1..=1, ())
        .context("wl_subcompositor required")?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).context("wl_shm required")?;
    // Moving the input surface during a grab can feed its displacement
    // back into the next pointer event. Keep it fixed on the output.
    let input = compositor.create_surface(&qh, ());
    let layer = shell.get_layer_surface(
        &input,
        Some(output),
        shell::Layer::Overlay,
        "moeland".into(),
        &qh,
        (),
    );
    let work_view = viewporter.get_viewport(&input, &qh, ());
    let _scale = scales.get_fractional_scale(&input, &qh, ());

    layer.set_size(0, 0);
    layer.set_anchor(
        layer::Anchor::Top | layer::Anchor::Left | layer::Anchor::Bottom | layer::Anchor::Right,
    );
    // Use the full output coordinate space, including areas reserved by
    // panels. Only the input region below should intercept pointer events.
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
    input.commit();

    while !app.configured && !app.closed {
        queue.blocking_dispatch(&mut app)?;
    }
    ensure!(!app.closed, "layer closed before first frame");
    let mut work = app.placement.work;
    ensure!(!work.contains(&0), "empty layer work area");
    app.controls.set_steps(desktop.zoom);
    app.placement.resize(work, app.controls.zoom());
    desktop
        .session
        .restore_view(&screen, &mut app)
        .context("restoring session.json, use --no-remember to bypass")?;
    let logical = app.placement.size();

    work_view.set_destination(work[0] as i32, work[1] as i32);
    // A single zero-filled ARGB pixel keeps the parent mapped without a
    // fullscreen swapchain. Only the model-sized child ever renders on GPU.
    let fd = rustix::fs::memfd_create("moeland-input", rustix::fs::MemfdFlags::CLOEXEC)?;
    rustix::fs::ftruncate(&fd, 4)?;
    let pool = shm.create_pool(fd.as_fd(), 4, &qh, ());
    let pixel = pool.create_buffer(0, 1, 1, 4, wl_shm::Format::Argb8888, &qh, ());
    pool.destroy();
    let empty = compositor.create_region(&qh, ());
    input.set_input_region(Some(&empty));
    input.attach(Some(&pixel), 0, 0);
    input.damage_buffer(0, 0, 1, 1);
    let window = compositor.create_surface(&qh, ());
    let child = subcompositor.get_subsurface(&window, &input, &qh, ());
    // Keep the child synchronized. The crop and subsurface position must
    // take effect on the same parent commit, even when paused.
    window.set_input_region(Some(&empty));
    empty.destroy();
    let viewport = viewporter.get_viewport(&window, &qh, ());
    let mut last_crop: Option<Crop> = None;
    input.commit();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let display = NonNull::new(conn.backend().display_ptr().cast()).context("null display")?;
    let handle = NonNull::new(window.id().as_ptr().cast()).context("null surface")?;
    // SAFETY: both proxies belong to this libwayland connection. The viewer is dropped
    // before window and conn on all paths, including early returns.
    let surface = unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(WaylandDisplayHandle::new(display).into()),
            raw_window_handle: WaylandWindowHandle::new(handle).into(),
        })?
    };
    let mut viewer = pollster::block_on(Viewer::new(
        &instance,
        surface,
        logical,
        assets.data(),
        Capabilities {
            can_quit: true,
            builtin_menu: true,
        },
    ))?;
    drop(assets);
    if let Some(mut pose) = desktop.pose.take() {
        ensure!(
            pose.parameters().iter().map(|p| &p.id).eq(viewer
                .scene()
                .pose()
                .parameters()
                .iter()
                .map(|p| &p.id)),
            "model changed during surface recreation"
        );
        pose.invalidate();
        *viewer.scene_mut().pose_mut() = pose;
    } else {
        viewer
            .scene_mut()
            .pose_mut()
            .set_paused(desktop.config.paused);
        desktop
            .session
            .restore_look(&desktop.path, viewer.scene_mut())?;
    }
    desktop.enable(viewer.scene_mut().pose_mut())?;
    desktop
        .bindings
        .apply(&desktop.path, viewer.scene_mut().pose_mut())?;
    desktop.warn(viewer.scene().pose());
    desktop.font(&app)?;

    let mut last_submit: Option<Instant> = None;

    let mut last_damage = Instant::now();
    let mut last_camera: Option<moeland_scene::Camera> = None;
    let mut last_zoom = app.controls.zoom();
    let mut mask_current = false;
    let mut model_region: Vec<[i32; 4]> = Vec::new();
    let mut previous = None;
    while !app.closed && !app.restart {
        let mut commit_input = false;
        let zoom = app.controls.zoom();
        if app.controls.is_open() && (last_zoom != zoom || work != app.placement.work) {
            app.placement.request_alignment();
        }
        last_zoom = zoom;
        if work != app.placement.work {
            work = app.placement.work;
            ensure!(!work.contains(&0), "empty layer work area");
            work_view.set_destination(work[0] as i32, work[1] as i32);
            commit_input = true;
        }
        app.placement.resize(work, zoom);
        let frame = app.frame();
        if let Some(panel) = frame.panel {
            app.controls.position_menu(panel);
        }
        let camera = frame.camera;
        app.dirty |= last_camera != Some(camera);
        let desired = Viewport {
            logical: frame.size,
            scale: app.scale,
        };
        if viewer.viewport() != desired {
            let old = viewer.viewport().logical;
            viewer.resize(desired)?;
            mask_current = false;
            // Opening the panel changes the buffer but not the portrait.
            // Map the previous silhouette through both cameras until readback.
            if let Some(before) = last_camera {
                for rect in &mut model_region {
                    for i in 0..2 {
                        let from = old[i] as f32;
                        let to = desired.logical[i] as f32;
                        let ratio = to * camera.extent[i] / (from * before.extent[i]);
                        let offset =
                            to * (0.5 + camera.offset[i]) - from * (0.5 + before.offset[i]) * ratio;
                        rect[i] = (rect[i] as f32 * ratio + offset).round() as i32;
                        rect[i + 2] = (rect[i + 2] as f32 * ratio).ceil() as i32;
                    }
                }
            }
            app.dirty = true;
        }
        app.update_tracking(desktop.hidden || !desktop.config.interaction.gaze, &qh);
        let scene = viewer.scene_mut();
        app.interact(scene, desktop.hidden || desktop.locked)?;
        let preview = app.controls.catalog.preview_id();
        match scene.preview(preview) {
            Ok(changed) => app.dirty |= changed,
            Err(error) => {
                eprintln!("preview: {error:#}");
                app.controls.catalog.report_error(error.to_string());
                scene.preview(None)?;
                app.dirty = true;
            }
        }
        if let Some([x, y]) = app.gaze.take() {
            scene.look_at(x, y)?;
        }
        if desktop.hidden || (scene.pose().paused() && !scene.preview_needs_tick()) {
            previous = None;
            last_submit = None;
            app.tick = false;
        }
        if app.tick {
            let now = Instant::now();
            if let Some(last) = previous.replace(now) {
                let dt = now.duration_since(last).as_secs_f64();
                app.dirty |= scene.pose_mut().advance(dt)?;
                app.dirty |= scene.advance_preview(dt)?;
            }
            app.tick = false;
        }

        if app.open_catalog {
            desktop.catalog(&mut app, viewer.scene().pose())?;
            app.open_catalog = false;
        }
        app.dirty |= app
            .thumbnails
            .update(&desktop.library, &viewer, &mut app.controls)?;
        let position = frame.origin;
        let crop = Crop::new(position, work, desired)?;
        if last_crop
            .as_ref()
            .is_none_or(|prev| prev.source != crop.source || prev.size != crop.size)
        {
            // Submit the source and destination with the matching GPU buffer.
            // A compositor may retain the old sampling region on a bufferless
            // commit, even when the model is paused.
            let [x, y, w, h] = crop.source;
            viewport.set_source(x, y, w, h);
            viewport.set_destination(crop.size[0], crop.size[1]);
            app.dirty = true;
        }
        if let Some(video) = &mut desktop.video
            && let Err(error) = video.update(&mut viewer, app.dirty, desktop.hidden)
        {
            let reason = format!("OBS: {error:#}");
            eprintln!("{reason}");
            desktop.video = None;
            desktop.video_error = Some(reason.clone());
            desktop.catalog(&mut app, viewer.scene().pose())?;
            app.controls.catalog.report_error(reason);
            app.dirty = true;
        }
        if app.dirty {
            app.controls.hidden = desktop.hidden;
            if let Err(error) = viewer.draw_with_camera(&mut app.controls, Some(camera)) {
                let msg = error.to_string();
                if msg.starts_with("retry frame:") {
                    last_crop = None;
                    eprintln!("{error:#}");
                    if !app.pending {
                        input.frame(&qh, ());
                        app.pending = true;
                        input.commit();
                    }
                    queue.blocking_dispatch(&mut app)?;
                    continue;
                }
                if (msg.starts_with("GPU device lost") || msg.starts_with("recreate surface"))
                    && !desktop.recovering
                {
                    eprintln!("{error:#}, rebuilding viewer");
                    desktop.recovering = true;
                    app.restart = true;
                    break;
                }
                return Err(error);
            }
            if last_camera.is_none() {
                desktop.session.select(&desktop.path, &screen)?;
            }
            commit_input = true;
            last_damage = Instant::now();
            last_camera = Some(camera);
            desktop.recovering = false;
            desktop
                .first
                .get_or_insert_with(|| desktop.start.elapsed().as_secs_f64() * 1000.);
            let now = Instant::now();
            if let Some(last) = last_submit.replace(now) {
                desktop
                    .timings
                    .push(now.duration_since(last).as_secs_f64() * 1000.);
                if desktop.timings.len() > 600 {
                    desktop.timings.remove(0);
                }
            }
            if app.controls.quit {
                break;
            }
            app.dirty = false;
            if let Some(command) = app.controls.catalog.take() {
                let keep_open = matches!(
                    command[0].as_str(),
                    "play" | "stop" | "interaction" | "bind"
                );
                let result = match command[0].as_str() {
                    "play" | "stop" => {
                        let scene = viewer.scene_mut();
                        let applied = if command[0] == "play" {
                            scene.choose(&command[1])
                        } else {
                            scene.clear_choice(&command[1])
                        };
                        applied
                            .and_then(|()| desktop.session.save_look(&desktop.path, scene.pose()))
                    }
                    _ => desktop
                        .request(server, &mut app, &mut viewer, command)
                        .map(|_| ()),
                };
                if let Err(error) = result {
                    eprintln!("menu: {error:#}");
                    app.controls.catalog.report_error(error.to_string());
                } else if !keep_open {
                    app.controls.close();
                }
                app.dirty = true;
            }
            app.dirty |= std::mem::take(&mut app.controls.catalog.repaint);
        }
        if let Some(mask) = viewer.poll_mask()? {
            model_region = mask;
            mask_current = true;
            // Sample the portrait alone, never the input region containing
            // the panel or the full-output grab. Do this once per layout change.
            if app.controls.is_open() && app.placement.needs_alignment() {
                let visible = model_region
                    .iter()
                    .filter_map(|&rect| crop.input_rect(position, rect))
                    .collect::<Vec<_>>();
                let old = app.placement.panel_origin();
                if app.placement.open_panel(&visible) && old != app.placement.panel_origin() {
                    app.sync_menu_pointer();
                    app.dirty = true;
                }
            }
        }
        if mask_current && !desktop.hidden && !app.controls.is_open() && frame.panel.is_none() {
            app.placement.keep_reachable(&model_region);
        }
        if app.controls.zoom() == zoom {
            desktop.session.track_view(&screen, &app);
        }
        if desktop.session.delay() == Some(std::time::Duration::ZERO) {
            desktop.session.flush()?;
        }
        let inactive = desktop.locked || desktop.hidden;
        let dragging = app.placement.dragging();
        let grab_handle = app.hit() != Hit::Control;
        if let Some(pointer) = &mut app.pointer {
            pointer.update(inactive, dragging, grab_handle, &app.controls);
        }
        let bounds = if inactive {
            Vec::new()
        } else if dragging {
            // A compositor can end the grab if a fast move leaves the old alpha mask.
            vec![[0, 0, work[0] as i32, work[1] as i32]]
        } else {
            model_region
                .iter()
                .copied()
                .chain(app.controls.menu_bounds())
                .filter_map(|rect| crop.input_rect(position, rect))
                .collect()
        };
        if last_crop
            .as_ref()
            .is_none_or(|prev| prev.position != crop.position)
        {
            child.set_position(crop.position[0], crop.position[1]);
            commit_input = true;
        }
        last_crop = Some(crop);
        if app.input_region != bounds {
            let region = compositor.create_region(&qh, ());
            for &[x, y, w, h] in &bounds {
                region.add(x, y, w, h);
            }
            input.set_input_region(Some(&region));
            region.destroy();
            app.input_region = bounds;
            commit_input = true;
        }
        // One callback at a time. Idle gaps between blinks need time but no GPU work.
        if (!desktop.hidden
            && (viewer.scene().pose().needs_tick() || viewer.scene().preview_needs_tick()))
            || viewer.mask_pending()
        {
            if !app.pending {
                previous.get_or_insert_with(Instant::now);
                input.frame(&qh, ());
                app.pending = true;
                commit_input = true;
            }
        } else {
            previous = None;
        }

        // Some compositors only sample cursor metadata on output commits.
        // When animation sleeps, damage one logical pixel on the transparent
        // parent. This needs neither a model redraw nor a new buffer.
        let pose = viewer.scene().pose();
        let refresh = !desktop.hidden
            && !pose.paused()
            && app.tracking.is_some()
            && app.pointer.is_some()
            && pose.tracks_cursor();
        let interval = std::time::Duration::from_millis(100);
        if refresh && last_damage.elapsed() >= interval {
            input.damage(0, 0, 1, 1);
            commit_input = true;
            last_damage = Instant::now();
        }
        if commit_input {
            input.commit();
        }
        // Read the deadline before comparing IDs so an expiry between the
        // two checks cannot strand a paused preview in poll().
        let preview_delay = app.controls.catalog.preview_delay();
        // Menu layout and a new alpha mask can change placement after drawing.
        if app.dirty
            || app.origin() != position
            || app.controls.zoom() != zoom
            || frame.panel.is_some() != app.controls.is_open()
            || app.controls.catalog.preview_id() != viewer.scene().preview_id()
        {
            continue;
        }
        conn.flush()?;
        if let Some(guard) = queue.prepare_read() {
            let mut events = vec![
                PollFd::from_borrowed_fd(guard.connection_fd(), PollFlags::IN),
                PollFd::new(&server.listener, PollFlags::IN),
            ];
            if let Some(video) = &desktop.video {
                events.push(PollFd::from_borrowed_fd(video.fd(), PollFlags::IN));
            }
            let timeout = refresh
                .then(|| interval.saturating_sub(last_damage.elapsed()))
                .into_iter()
                .chain(
                    app.thumbnails
                        .busy()
                        .then_some(std::time::Duration::from_millis(16)),
                )
                .chain(preview_delay)
                .chain(desktop.session.delay())
                .chain(desktop.video.as_ref().and_then(video::Output::delay))
                .min()
                .map(|wait| rustix::event::Timespec {
                    tv_sec: 0,
                    tv_nsec: wait.as_nanos() as _,
                });
            match poll(&mut events, timeout.as_ref()) {
                Err(rustix::io::Errno::INTR) => continue,
                result => {
                    result?;
                }
            }
            let (wayland, ipc) = (
                !events[0].revents().is_empty(),
                !events[1].revents().is_empty(),
            );
            if wayland {
                guard.read()?;
            } else {
                drop(guard);
            }
            queue.dispatch_pending(&mut app)?;
            if ipc
                && let Err(e) =
                    server.serve(|args| desktop.request(server, &mut app, &mut viewer, args))
            {
                eprintln!("IPC: {e:#}");
            }
        } else {
            queue.dispatch_pending(&mut app)?;
        }
    }
    desktop.session.track_view(&screen, &app);
    desktop.session.flush()?;
    if app.unplugged {
        queue.roundtrip(&mut app)?;
        let name = app
            .outputs
            .values()
            .map(|(_, name)| name)
            .find(|name| !name.is_empty())
            .context("all displays removed")?;
        let reason = format!("output {:?} removed, moving to {name}", desktop.output);
        eprintln!("{reason}");
        desktop.migration = Some(reason);
        desktop.output = Some(name.clone());
        app.restart = true;
    }
    if let Some(video) = &mut desktop.video {
        video.reset();
    }
    desktop.zoom = app.controls.steps();
    desktop.pose = Some(viewer.into_pose());
    viewport.destroy();
    child.destroy();
    window.destroy();
    work_view.destroy();
    layer.destroy();
    input.destroy();
    pixel.destroy();
    conn.flush()?;
    Ok(app.restart)
}

#[derive(Default)]
struct App {
    outputs: std::collections::BTreeMap<u32, (wl_output::WlOutput, String)>,
    open_catalog: bool,
    touch: touch::Touch,
    thumbnails: thumbnails::Thumbnails,
    input_region: Vec<[i32; 4]>,
    active: u32,
    restart: bool,
    unplugged: bool,
    configured: bool,
    scale: f32,
    placement: Placement,
    closed: bool,
    dirty: bool,
    tick: bool,
    pending: bool,
    gaze: Option<[f32; 2]>,
    tracking: Option<tracking::OutputCursor>,
    cursors: Option<CursorManager>,
    pointer: Option<Pointer>,
    position: [f32; 2],
    controls: Controls,
}

impl App {
    fn update_tracking(&mut self, hidden: bool, qh: &QueueHandle<Self>) {
        let Some(cursor) = &mut self.tracking else {
            return;
        };
        let Some(pointer) = self.pointer.as_ref().filter(|_| !hidden) else {
            cursor.stop();
            return;
        };
        cursor.start(&pointer.device, qh);
        if !self.placement.dragging_model()
            && let Some(point) =
                cursor.position(self.scale, pointer.focused().then_some(self.position))
        {
            self.gaze = Some(gaze(
                point,
                self.placement.origin,
                self.placement.canvas,
                self.placement.work,
            ));
        }
    }

    fn pointer_left(&mut self) {
        self.touch.leave();
        self.placement.end();
        // Losing pointer focus ends interaction, not output tracking.
        self.dirty |= self.controls.pointer_gone();
    }

    fn hit(&self) -> Hit {
        self.placement.hit(self.position, self.controls.is_open())
    }

    fn sync_menu_pointer(&mut self) {
        if self.pointer.as_ref().is_some_and(Pointer::focused) {
            let [x, y] = Placement::local(self.origin(), self.position);
            self.controls.pointer(x, y, None);
        }
    }

    fn frame(&self) -> placement::Frame {
        self.placement
            .frame(self.controls.zoom(), self.controls.is_open())
    }

    fn origin(&self) -> [i32; 2] {
        self.frame().origin
    }
}

delegate_noop!(App: ignore wp_viewport::WpViewport);
delegate_noop!(App: ignore wp_viewporter::WpViewporter);
delegate_noop!(App: ignore scale_manager::WpFractionalScaleManagerV1);

impl Dispatch<scale::WpFractionalScaleV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &scale::WpFractionalScaleV1,
        event: scale::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let scale::Event::PreferredScale { scale } = event {
            app.scale = scale as f32 / 120.;
        }
    }
}

delegate_noop!(App: ignore wl_shm::WlShm);
delegate_noop!(App: ignore wl_shm_pool::WlShmPool);
delegate_noop!(App: ignore wl_buffer::WlBuffer);
delegate_noop!(App: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(App: ignore wl_subsurface::WlSubsurface);
delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_region::WlRegion);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore shell::ZwlrLayerShellV1);

impl App {
    fn bind_output(
        &mut self,
        reg: &wl_registry::WlRegistry,
        id: u32,
        version: u32,
        qh: &QueueHandle<Self>,
    ) {
        let output = reg.bind::<wl_output::WlOutput, _, _>(id, version.min(4), qh, id);
        self.outputs.insert(id, (output, String::new()));
    }
}
impl Dispatch<wl_output::WlOutput, u32> for App {
    fn event(
        app: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some((_, label)) = app.outputs.get_mut(id)
        {
            *label = name;
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(
        app: &mut Self,
        reg: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" => app.bind_output(reg, name, version, qh),
            wl_registry::Event::GlobalRemove { name } => {
                app.outputs.remove(&name);
                if name == app.active {
                    app.unplugged = true;
                    app.restart = true;
                }
            }
            _ => (),
        }
    }
}

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for App {
    fn event(
        app: &mut Self,
        layer: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                if !app.configured {
                    app.placement = Placement::initial([width, height]);
                } else {
                    app.placement.resize([width, height], app.controls.zoom());
                }
                layer.ack_configure(serial);
                app.configured = true;
                app.dirty = true;
            }
            layer::Event::Closed => app.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(
        app: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Pointer) {
                app.pointer
                    .get_or_insert_with(|| Pointer::new(seat, app.cursors.as_ref(), qh));
            } else if let Some(pointer) = app.pointer.take() {
                if let Some(cursor) = &mut app.tracking {
                    cursor.stop();
                }
                app.pointer_left();
                app.gaze = Some([0., 0.]);
                pointer.release();
            }
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        app.pending = false;
        app.tick = true;
    }
}

fn gaze(point: [f32; 2], origin: [i32; 2], canvas: [u32; 2], output: [u32; 2]) -> [f32; 2] {
    let axis = |i: usize| {
        let half = canvas[i] as f32 * 0.5;
        let center = origin[i] as f32 + half;
        let delta = point[i] - center;
        let edge = if delta < 0. {
            center
        } else {
            output[i] as f32 - center
        };
        // Preserve sensitivity at the model centre but spread the remaining
        // turn over the distance to the output edge, even on a wide display.
        let reach = edge.max(half);
        (delta / (half + delta.abs() * (1. - half / reach))).clamp(-1., 1.)
    };
    [axis(0), -axis(1)]
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(
        app: &mut Self,
        device: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::{Axis::VerticalScroll, ButtonState::Pressed, Event};
        let [x, y] = Placement::local(app.origin(), app.position);
        let Some(pointer) = app.pointer.as_mut().filter(|p| &p.device == device) else {
            return;
        };
        if let Event::Enter { serial, .. } = event {
            pointer.enter(serial);
        }
        match event {
            Event::Leave { .. } => {
                pointer.leave();
                app.pointer_left();
                return;
            }
            Event::Enter {
                surface_x,
                surface_y,
                ..
            }
            | Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                let prev = app.position;
                app.position = [surface_x as f32, surface_y as f32];
                if app.placement.dragging() {
                    if app.placement.dragging_model() && !app.touch.motion(app.position, prev) {
                        return;
                    }
                    app.placement.drag(app.position);
                    app.dirty |= app.controls.is_open();
                    if app.placement.dragging_model() {
                        return;
                    }
                }
                if !app.controls.is_open() {
                    app.touch
                        .hover(Placement::local(app.placement.origin, app.position));
                }
                // A menu consumes clicks, but movement is still a gaze target.
                app.gaze = Some(gaze(
                    app.position,
                    app.placement.origin,
                    app.placement.canvas,
                    app.placement.work,
                ));
                if !app.controls.is_open() || app.placement.dragging() {
                    return;
                }
                let local = Placement::local(app.origin(), app.position);
                app.controls.pointer(local[0], local[1], None);
            }
            Event::Button {
                button: 0x111,
                state: WEnum::Value(Pressed),
                ..
            } if !app.placement.dragging() => {
                if !app.controls.is_open() && !app.placement.open_panel(&app.input_region) {
                    eprintln!("cannot place menu without a visible input region");
                    return;
                }
                app.controls.menu(x, y);
                app.open_catalog = app.controls.is_open();
                if app.open_catalog {
                    app.sync_menu_pointer();
                }
            }
            Event::Button {
                button: 0x110,
                state: WEnum::Value(state),
                time,
                ..
            } => {
                // Route the whole gesture to its press target, even if the
                // pointer ends over a card or the panel moves under it.
                if state == Pressed {
                    match app.hit() {
                        Hit::Model => {
                            app.touch.begin(app.position);
                            app.placement.begin(app.position);
                        }
                        Hit::Title => app.placement.begin_title(app.position),
                        Hit::Control => app.controls.pointer(x, y, Some(true)),
                    }
                    if app.placement.dragging() {
                        app.controls.pointer_gone();
                    }
                } else if app.placement.dragging() {
                    if app.placement.dragging_model() {
                        app.touch.release(app.placement.origin);
                    }
                    app.placement.release(time);
                    app.sync_menu_pointer();
                } else {
                    app.controls.pointer(x, y, Some(false));
                }
                if !app.controls.is_open() {
                    return;
                }
            }
            // Use just axis, never double-count the associated discrete/value120 event.
            Event::Axis {
                axis: WEnum::Value(VerticalScroll),
                value,
                ..
            } if value != 0. && !app.placement.dragging() => app.controls.scroll(value < 0.),
            _ => return,
        }
        app.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gaze_continues_beyond_both_canvas_edges() {
        let at = |point| gaze(point, [1500, 840], SIZE, [1920, 1440]);
        let near = at([1400., 800.]);
        let far = at([700., 400.]);
        assert!(-1. < far[0] && far[0] < near[0] && near[0] < 0.);
        assert!(1. > far[1] && far[1] > near[1] && near[1] > 0.);
        assert_eq!(at([1710., 1140.]), [0., 0.]);
        assert_eq!(at([0., 0.]), [-1., 1.]);
        assert_eq!(at([1920., 1440.]), [1., -1.]);
    }

    #[test]
    fn screen_top_means_look_up() {
        assert_eq!(gaze([210., 0.], [0, 0], SIZE, SIZE), [0., 1.]);
        assert_eq!(gaze([210., 600.], [0, 0], SIZE, SIZE), [0., -1.]);
    }
}

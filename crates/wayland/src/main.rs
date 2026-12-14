use anyhow::{Context, Result, ensure};
use moeland_scene::{ModelData, references};
use moeland_viewer::{Capabilities, Controls, Viewer};
use raw_window_handle::{WaylandDisplayHandle, WaylandWindowHandle};
use std::{fs, path::Path, ptr::NonNull, time::Instant};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_callback, wl_compositor, wl_pointer, wl_region, wl_registry, wl_seat, wl_surface,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};

const SIZE: [u32; 2] = [420, 600];

fn load(path: &Path) -> Result<Vec<Vec<u8>>> {
    let path = path
        .canonicalize()
        .with_context(|| path.display().to_string())?;
    let root = path.parent().context("manifest has no parent")?;
    references(&fs::read(&path)?)?
        .into_iter()
        .map(|name| {
            let asset = root
                .join(&name)
                .canonicalize()
                .with_context(|| name.clone())?;
            ensure!(
                asset.starts_with(root),
                "asset escapes model directory: {name}"
            );
            fs::read(asset).context(name)
        })
        .collect()
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().context("usage: moeland <model.model3.json>")?;
    ensure!(args.next().is_none(), "expected one model path");
    if path == "--help" {
        println!("moeland <model.model3.json>\nRight click for menu, scroll to zoom.");
        return Ok(());
    }
    let assets = load(Path::new(&path))?;
    let (moc, textures) = assets.split_first().context("missing MOC3")?;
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
    let window = compositor.create_surface(&qh, ());
    let layer = shell.get_layer_surface(
        &window,
        None,
        shell::Layer::Overlay,
        "moeland".into(),
        &qh,
        (),
    );
    layer.set_size(SIZE[0], SIZE[1]);
    layer.set_anchor(layer::Anchor::Bottom | layer::Anchor::Right);
    layer.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
    window.commit();

    let mut app = App::default();
    while !app.configured && !app.closed {
        queue.blocking_dispatch(&mut app)?;
    }
    ensure!(!app.closed, "layer closed before first frame");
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
        SIZE,
        ModelData { moc, textures },
        Capabilities {
            can_quit: true,
            builtin_menu: true,
        },
    ))?;
    drop(assets);
    let mut last_region = Vec::new();
    let mut previous = None;
    while !app.closed {
        let pose = viewer.scene_mut().pose_mut();
        if let Some([x, y]) = app.gaze.take() {
            pose.look_at(x, y)?;
        }
        if app.tick {
            let now = Instant::now();
            if let Some(last) = previous.replace(now) {
                app.dirty |= pose.advance(now.duration_since(last).as_secs_f64())?;
            }
            app.tick = false;
        }
        let mut commit = false;
        if app.dirty {
            viewer.draw(&mut app.controls)?;
            if app.controls.quit {
                break;
            }
            let mut bounds = viewer.scene_mut().mesh_bounds(SIZE, app.controls.zoom());
            bounds.extend(app.controls.menu_bounds());
            if last_region != bounds {
                let region = compositor.create_region(&qh, ());
                for &[x, y, w, h] in &bounds {
                    region.add(x, y, w, h);
                }
                window.set_input_region(Some(&region));
                region.destroy();
                last_region = bounds;
                commit = true;
            }
            app.dirty = false;
        }
        // One callback at a time. Idle gaps between blinks need time but no GPU work.
        if viewer.scene().pose().needs_tick() {
            if !app.pending {
                previous.get_or_insert_with(Instant::now);
                window.frame(&qh, ());
                app.pending = true;
                commit = true;
            }
        } else {
            previous = None;
        }
        if commit {
            window.commit();
        }
        queue.blocking_dispatch(&mut app)?;
    }
    drop(viewer);
    layer.destroy();
    window.destroy();
    conn.flush()?;
    Ok(())
}

#[derive(Default)]
struct App {
    configured: bool,
    closed: bool,
    dirty: bool,
    tick: bool,
    pending: bool,
    gaze: Option<[f32; 2]>,
    pointer: Option<wl_pointer::WlPointer>,
    position: [f32; 2],
    controls: Controls,
}

delegate_noop!(App: ignore wl_compositor::WlCompositor);
delegate_noop!(App: ignore wl_region::WlRegion);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore shell::ZwlrLayerShellV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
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
            layer::Event::Configure { serial, .. } => {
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
                app.pointer.get_or_insert_with(|| seat.get_pointer(qh, ()));
            } else if let Some(pointer) = app.pointer.take() {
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

fn gaze([x, y]: [f32; 2]) -> [f32; 2] {
    [
        (2. * x / SIZE[0] as f32 - 1.).clamp(-1., 1.),
        (1. - 2. * y / SIZE[1] as f32).clamp(-1., 1.),
    ]
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::{Axis::VerticalScroll, ButtonState::Pressed, Event};
        let [x, y] = app.position;
        match event {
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
                app.position = [surface_x as f32, surface_y as f32];
                if !app.controls.is_open() {
                    app.gaze = Some(gaze(app.position));
                    return;
                }
                app.controls.pointer(app.position[0], app.position[1], None);
            }
            Event::Leave { .. } => {
                app.gaze = Some([0., 0.]);
                return;
            }
            Event::Button {
                button: 0x111,
                state: WEnum::Value(Pressed),
                ..
            } => app.controls.menu(x, y),
            Event::Button {
                button: 0x110,
                state: WEnum::Value(state),
                ..
            } => app.controls.pointer(x, y, Some(state == Pressed)),
            // Use just axis, never double-count the associated discrete/value120 event.
            Event::Axis {
                axis: WEnum::Value(VerticalScroll),
                value,
                ..
            } if value != 0. => app.controls.scroll(value < 0.),
            _ => return,
        }
        app.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_top_means_look_up() {
        assert_eq!(gaze([210., 0.]), [0., 1.]);
        assert_eq!(gaze([210., 600.]), [0., -1.]);
    }
}

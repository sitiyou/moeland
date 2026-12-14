mod placement;
use anyhow::{Context, Result, ensure};
use moeland::ModelFiles;
use moeland_viewer::{Capabilities, Controls, Viewer, Viewport};
use placement::Placement;
use raw_window_handle::{WaylandDisplayHandle, WaylandWindowHandle};
use std::{path::Path, ptr::NonNull, time::Instant};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_callback, wl_compositor, wl_pointer, wl_region, wl_registry, wl_seat, wl_surface,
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
    let path = args.next().context("usage: moeland <model.model3.json>")?;
    ensure!(args.next().is_none(), "expected one model path");
    if path == "--help" {
        println!("moeland <model.model3.json>\nRight click for menu, scroll to zoom.");
        return Ok(());
    }
    let assets = ModelFiles::read(Path::new(&path))?;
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
    let window = compositor.create_surface(&qh, ());
    let layer = shell.get_layer_surface(
        &window,
        None,
        shell::Layer::Overlay,
        "moeland".into(),
        &qh,
        (),
    );
    let viewport = viewporter.get_viewport(&window, &qh, ());
    let _scale = scales.get_fractional_scale(&window, &qh, ());
    // Ask the compositor for the usable rect before choosing our anchored size.
    layer.set_size(0, 0);
    layer.set_anchor(
        layer::Anchor::Top | layer::Anchor::Left | layer::Anchor::Bottom | layer::Anchor::Right,
    );
    layer.set_keyboard_interactivity(layer::KeyboardInteractivity::None);
    window.commit();

    let mut app = App {
        scale: 1.,
        ..Default::default()
    };
    while !app.configured && !app.closed {
        queue.blocking_dispatch(&mut app)?;
    }
    ensure!(!app.closed, "layer closed before first frame");
    let logical = app.placement.size();
    ensure!(!logical.contains(&0), "empty layer work area");
    layer.set_size(logical[0], logical[1]);
    layer.set_anchor(layer::Anchor::Top | layer::Anchor::Left);
    viewport.set_destination(logical[0] as i32, logical[1] as i32);
    let mut origin = app.placement.origin;
    layer.set_margin(origin[1], 0, 0, origin[0]);
    window.commit();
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
    let mut last_region = None;
    let mut model_region = Vec::new();
    let mut previous = None;
    while !app.closed {
        let desired = Viewport {
            logical,
            scale: app.scale,
        };
        if viewer.viewport() != desired {
            viewer.resize(desired)?;
            app.dirty = true;
        }
        if let Some(position) = app.drag.take() {
            app.placement.drag(position);
        }
        if origin != app.placement.origin {
            origin = app.placement.origin;
            layer.set_margin(origin[1], 0, 0, origin[0]);
            window.commit();
        }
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
            app.dirty = false;
        }
        if let Some(mask) = viewer.poll_mask()? {
            model_region = mask;
        }
        let mut bounds = model_region.clone();
        bounds.extend(app.controls.menu_bounds());
        if last_region.as_ref() != Some(&bounds) {
            let region = compositor.create_region(&qh, ());
            for &[x, y, w, h] in &bounds {
                region.add(x, y, w, h);
            }
            window.set_input_region(Some(&region));
            region.destroy();
            last_region = Some(bounds);
            commit = true;
        }
        // One callback at a time. Idle gaps between blinks need time but no GPU work.
        if viewer.scene().pose().needs_tick() || viewer.mask_pending() {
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
    scale: f32,
    placement: Placement,
    drag: Option<[f32; 2]>,
    closed: bool,
    dirty: bool,
    tick: bool,
    pending: bool,
    gaze: Option<[f32; 2]>,
    pointer: Option<wl_pointer::WlPointer>,
    position: [f32; 2],
    controls: Controls,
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
            layer::Event::Configure {
                serial,
                width,
                height,
            } => {
                if !app.configured {
                    app.placement = Placement::initial([width, height]);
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

fn gaze([x, y]: [f32; 2], size: [u32; 2]) -> [f32; 2] {
    [
        (2. * x / size[0] as f32 - 1.).clamp(-1., 1.),
        (1. - 2. * y / size[1] as f32).clamp(-1., 1.),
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
                if app.placement.grab.is_some() {
                    app.drag = Some(app.position);
                    return;
                }
                if !app.controls.is_open() {
                    app.gaze = Some(gaze(app.position, app.placement.size()));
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
            } if app.placement.grab.is_none() => app.controls.menu(x, y),
            Event::Button {
                button: 0x110,
                state: WEnum::Value(state),
                ..
            } => {
                if app.controls.is_open() {
                    app.controls.pointer(x, y, Some(state == Pressed));
                } else if state == Pressed {
                    app.placement.begin([x, y]);
                } else {
                    if let Some(position) = app.drag.take() {
                        app.placement.drag(position);
                    }
                    app.placement.grab = None;
                }
            }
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
        assert_eq!(gaze([210., 0.], SIZE), [0., 1.]);
        assert_eq!(gaze([210., 600.], SIZE), [0., -1.]);
    }
}

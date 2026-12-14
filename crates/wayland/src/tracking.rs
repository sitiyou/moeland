//! Observe cursor metadata on the selected output. No capture session for
//! image buffers is requested, and these events never drive clicks or drags.
use crate::App;
use anyhow::Result;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{BindError, GlobalList},
    protocol::{wl_output::WlOutput, wl_pointer::WlPointer},
};
use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1 as Source,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as Sources,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_cursor_session_v1::{
            Event, ExtImageCopyCaptureCursorSessionV1 as Session,
        },
        ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1 as Manager,
    },
};

delegate_noop!(App: ignore Sources);
delegate_noop!(App: ignore Source);
delegate_noop!(App: ignore Manager);

pub struct OutputCursor {
    manager: Manager,
    source: Source,
    session: Option<Session>,
    pixels: Option<[i32; 2]>,
}

impl OutputCursor {
    pub fn bind(
        globals: &GlobalList,
        output: &WlOutput,
        qh: &QueueHandle<App>,
    ) -> Result<Option<Self>> {
        let managers: Result<(Manager, Sources), BindError> =
            globals.bind(qh, 1..=1, ()).and_then(|manager| {
                globals
                    .bind(qh, 1..=1, ())
                    .map(|sources| (manager, sources))
            });
        let (manager, sources) = match managers {
            Ok(pair) => pair,
            Err(BindError::NotPresent) => {
                eprintln!(
                    "Wayland output cursor metadata unavailable, gaze limited to the input region"
                );
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        let source = sources.create_source(output, qh, ());
        sources.destroy();
        Ok(Some(Self {
            manager,
            source,
            session: None,
            pixels: None,
        }))
    }

    pub fn start(&mut self, pointer: &WlPointer, qh: &QueueHandle<App>) {
        self.session.get_or_insert_with(|| {
            self.manager
                .create_pointer_cursor_session(&self.source, pointer, qh, ())
        });
    }

    pub fn stop(&mut self) {
        if let Some(session) = self.session.take() {
            session.destroy();
        }
        self.pixels = None;
    }

    pub fn position(&self, scale: f32) -> Option<[f32; 2]> {
        // The protocol reports the hotspot in transformed output pixels.
        // Rotation is already applied. The layer uses logical coordinates.
        self.pixels.map(|pos| pos.map(|v| v as f32 / scale))
    }

    pub fn status(&self) -> &'static str {
        if self.session.is_none() {
            "inactive"
        } else if self.pixels.is_some() {
            "output"
        } else {
            "waiting"
        }
    }
}

impl Dispatch<Session, ()> for App {
    fn event(
        app: &mut Self,
        session: &Session,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(cursor) = app.tracking.as_mut() else {
            return;
        };
        if cursor.session.as_ref() != Some(session) {
            return;
        }
        match event {
            Event::Position { x, y } => cursor.pixels = Some([x, y]),
            Event::Leave => cursor.pixels = None,
            _ => (),
        }
    }
}

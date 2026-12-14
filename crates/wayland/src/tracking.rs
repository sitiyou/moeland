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

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    #[default]
    Auto,
    Pixels,
    Logical,
}

impl Units {
    // Match only unambiguous, near-simultaneous samples. Both streams
    // can be coalesced, or delivered in different compositor frames.
    fn observe(&mut self, raw: [f32; 2], local: [f32; 2], scale: f32) {
        if *self != Self::Auto || scale == 1. || local.iter().any(|&v| v < 0.) {
            return;
        }
        let error = |factor: f32| {
            (0..2)
                .map(|i| (raw[i] - local[i] * factor).abs())
                .fold(0., f32::max)
        };
        let (px, logical) = (error(scale), error(1.));
        if logical <= 2. && px >= 8. {
            *self = Self::Logical;
        } else if px <= 2. && logical >= 8. {
            *self = Self::Pixels;
        }
    }

    fn convert(self, raw: [f32; 2], scale: f32) -> [f32; 2] {
        match self {
            Self::Logical => raw,
            // Until the first match use the protocol's transformed pixels.
            Self::Auto | Self::Pixels => raw.map(|v| v / scale),
        }
    }
}

pub struct OutputCursor {
    manager: Manager,
    source: Source,
    session: Option<Session>,
    raw: Option<[f32; 2]>,
    units: Units,
}

impl OutputCursor {
    pub fn bind(
        globals: &GlobalList,
        output: &WlOutput,
        units: Units,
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
            raw: None,
            units,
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
        self.raw = None;
    }

    pub fn position(&mut self, scale: f32, local: Option<[f32; 2]>) -> Option<[f32; 2]> {
        let raw = self.raw?;
        if let Some(point) = local
            && point.iter().all(|&v| v >= 0.)
        {
            self.units.observe(raw, point, scale);
            return Some(point);
        }
        Some(self.units.convert(raw, scale))
    }

    pub fn units(&self) -> &'static str {
        match self.units {
            Units::Logical => "logical",
            Units::Pixels => "pixels",
            Units::Auto => "auto",
        }
    }

    pub fn status(&self) -> &'static str {
        if self.session.is_none() {
            "inactive"
        } else if self.raw.is_some() {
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
            Event::Position { x, y } => cursor.raw = Some([x as f32, y as f32]),
            Event::Leave => cursor.raw = None,
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_both_output_coordinate_systems_without_guessing_from_stale_events() {
        for scale in [1.25, 1.5, 2.] {
            for unit in [Units::Logical, Units::Pixels] {
                let mut detected = Units::Auto;
                let point = [816., 320.];
                let raw = point.map(|v| if unit == Units::Logical { v } else { v * scale });
                detected.observe(raw, [-1., -1.], scale);
                detected.observe(raw, [300., 200.], scale);
                detected.observe([1., 1.], [1., 1.], scale);
                assert_eq!(detected, Units::Auto);
                detected.observe(raw, [816.2, 320.], scale);
                assert_eq!(detected, unit);
                assert_eq!(detected.convert(raw, scale), point);
            }
        }
    }
}

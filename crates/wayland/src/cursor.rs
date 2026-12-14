use crate::App;
use anyhow::Result;
use moeland_viewer::Controls;
use wayland_client::{
    QueueHandle, delegate_noop,
    globals::{BindError, GlobalList},
    protocol::{wl_pointer::WlPointer, wl_seat::WlSeat},
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    Shape, WpCursorShapeDeviceV1,
};
pub use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1 as CursorManager;

delegate_noop!(App: ignore CursorManager);
delegate_noop!(App: ignore WpCursorShapeDeviceV1);

pub fn bind(globals: &GlobalList, qh: &QueueHandle<App>) -> Result<Option<CursorManager>> {
    match globals.bind(qh, 1..=1, ()) {
        Ok(manager) => Ok(Some(manager)),
        Err(BindError::NotPresent) => {
            eprintln!("wp_cursor_shape_manager_v1 unavailable, cursor styling disabled");
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

pub struct Pointer {
    pub device: WlPointer,
    cursor: Option<WpCursorShapeDeviceV1>,
    enter_serial: Option<u32>,
    current: Option<Shape>,
}

impl Pointer {
    pub fn new(seat: &WlSeat, manager: Option<&CursorManager>, qh: &QueueHandle<App>) -> Self {
        let device = seat.get_pointer(qh, ());
        let cursor = manager.map(|manager| manager.get_pointer(&device, qh, ()));
        Self {
            device,
            cursor,
            enter_serial: None,
            current: None,
        }
    }

    pub fn enter(&mut self, serial: u32) {
        // The compositor requires the latest enter serial, including when
        // returning to the same model after crossing a transparent gap.
        self.enter_serial = Some(serial);
        self.current = None;
    }

    pub fn focused(&self) -> bool {
        self.enter_serial.is_some()
    }

    pub fn leave(&mut self) {
        self.enter_serial = None;
    }

    pub fn update(
        &mut self,
        inactive: bool,
        dragging: bool,
        grab_handle: bool,
        controls: &Controls,
    ) {
        let (Some(cursor), Some(serial)) = (&self.cursor, self.enter_serial) else {
            return;
        };
        let shape = if inactive {
            Shape::Default
        } else if dragging {
            Shape::Grabbing
        } else if grab_handle {
            Shape::Grab
        } else if controls.menu_action_hovered() {
            Shape::Pointer
        } else {
            Shape::Default
        };
        if self.current != Some(shape) {
            cursor.set_shape(serial, shape);
            self.current = Some(shape);
        }
    }

    pub fn release(self) {
        if let Some(cursor) = self.cursor {
            cursor.destroy();
        }
        self.device.release();
    }
}

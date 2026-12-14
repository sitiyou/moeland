//! Send a real implicit pointer grab to an isolated Sway test session.
use anyhow::{Result, ensure};
use std::{thread::sleep, time::Duration};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_pointer::ButtonState, wl_registry::WlRegistry},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};
struct Test;
delegate_noop!(Test: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(Test: ignore ZwlrVirtualPointerV1);
impl Dispatch<WlRegistry, GlobalListContents> for Test {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
fn main() -> Result<()> {
    ensure!(
        std::env::var("MOELAND_TEST_DISPLAY")? == std::env::var("XDG_RUNTIME_DIR")?,
        "requires isolated compositor"
    );
    let conn = Connection::connect_to_env()?;
    let (globals, events) = registry_queue_init::<Test>(&conn)?;
    let qh = events.handle();
    let manager: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=1, ())?;
    let pointer = manager.create_virtual_pointer(None, &qh, ());
    let sync = || -> Result<()> {
        pointer.frame();
        conn.roundtrip()?;
        sleep(Duration::from_millis(70));
        Ok(())
    };
    pointer.button(100, 0x110, ButtonState::Pressed);
    sync()?;
    for i in 0..5 {
        pointer.motion(170 + i * 70, -38., -16.);
        sync()?;
    }
    pointer.button(520, 0x110, ButtonState::Released);
    sync()?;
    Ok(())
}

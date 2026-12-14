//! Send a real implicit pointer grab to an isolated Wayland test session.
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
    let origin = || -> Result<[i32; 2]> {
        let status = moeland::ipc::request(&["status".into()])?;
        Ok(serde_json::from_value(status["origin"].clone())?)
    };
    let start = origin()?;
    let status = moeland::ipc::request(&["status".into()])?;
    let [width, height]: [u32; 2] = serde_json::from_value(status["logical"].clone())?;
    // Start on the portrait of a newly opened, bottom-right anchored viewer.
    let [w, h] = [
        u32::try_from(start[0])? + width,
        u32::try_from(start[1])? + height,
    ];
    pointer.motion_absolute(10, w - width / 2 - 1, h - height * 3 / 5, w, h);
    sync()?;
    pointer.motion(50, 1., 0.);
    sync()?;
    pointer.button(100, 0x110, ButtonState::Pressed);
    sync()?;
    let mut expected = start;
    // First five samples caught the moving-origin bug on Hyprland. Reverse
    // direction and jump beyond the old mask before returning to the endpoint.
    let up = (start[1] / 5).min(16);
    let moves = [
        [-38, -up],
        [-38, -up],
        [-38, -up],
        [-38, -up],
        [-38, -up],
        [95, 2 * up],
        [-300, 0],
        [205, -2 * up],
    ];
    for (i, [dx, dy]) in moves.into_iter().enumerate() {
        pointer.motion(170 + i as u32 * 70, dx.into(), dy.into());
        sync()?;
        expected[0] += dx;
        expected[1] += dy;
        let actual = origin()?;
        ensure!(
            actual == expected,
            "drag step {i}: expected {expected:?}, got {actual:?}"
        );
    }
    pointer.button(760, 0x110, ButtonState::Released);
    sync()?;
    pointer.motion(830, 30., 0.);
    sync()?;
    ensure!(
        origin()? == expected,
        "viewer followed the pointer after release"
    );
    println!("drag positions verified: {start:?} -> {expected:?}");
    Ok(())
}

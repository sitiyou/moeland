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
    let capture = |[x, y]: [i32; 2]| -> Result<()> {
        if let Some(dir) = std::env::var_os("MOELAND_TEST_FRAMES") {
            let path = std::path::PathBuf::from(dir).join(format!("{x}_{y}.png"));
            ensure!(
                std::process::Command::new("grim")
                    .arg(path)
                    .status()?
                    .success(),
                "screenshot failed"
            );
        }
        Ok(())
    };
    let start = origin()?;
    capture(start)?;
    let status = moeland::ipc::request(&["status".into()])?;
    let [width, height]: [u32; 2] = serde_json::from_value(status["logical"].clone())?;
    if status["canvas"] != status["logical"] {
        // Sway's cursor set command defers motion until button release.
        // Inject real relative motion during the grab instead.
        let [cx, cy]: [i32; 2] = serde_json::from_value(status["canvas_origin"].clone())?;
        pointer.motion_absolute(10, width / 2, height / 2, width, height);
        sync()?;
        let mut delta = [0, 0];
        for (t, dx, dy) in [(100, 120, -80), (400, -120, 80)] {
            pointer.button(t, 0x110, ButtonState::Pressed);
            sync()?;
            pointer.motion(t + 70, dx.into(), dy.into());
            sync()?;
            delta[0] += dx;
            delta[1] += dy;
            let current = moeland::ipc::request(&["status".into()])?;
            let actual: [i32; 2] = serde_json::from_value(current["canvas_origin"].clone())?;
            ensure!(
                actual == [cx + delta[0], cy + delta[1]],
                "pan {delta:?} moved to {actual:?}"
            );
            capture(actual)?;
            pointer.button(t + 140, 0x110, ButtonState::Released);
            sync()?;
        }
        return Ok(());
    }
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
    let up = 16;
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
    // Re-grab the same opaque point after releasing in each corner.
    let grip = [(width / 2) as i32, (height * 2 / 5) as i32];
    let mut previous = expected;
    let right = w as i32 - 60;
    let bottom = h as i32 - 8;
    for (i, [x, y]) in [
        [60, 60],
        [right, 60],
        [right, bottom],
        [w as i32 / 2, bottom],
        [60, h as i32 - 60],
        [expected[0] + grip[0], expected[1] + grip[1]],
    ]
    .into_iter()
    .enumerate()
    {
        let time = 900 + 800 * i as u32;
        pointer.motion_absolute(
            time,
            (previous[0] + grip[0] - 1) as u32,
            (previous[1] + grip[1]) as u32,
            w,
            h,
        );
        sync()?;
        pointer.motion(time + 70, 1., 0.);
        sync()?;
        pointer.button(time + 140, 0x110, ButtonState::Pressed);
        sync()?;
        pointer.motion(
            time + 210,
            (x - grip[0] - previous[0]).into(),
            (y - grip[1] - previous[1]).into(),
        );
        sync()?;
        if [x, y] == [w as i32 / 2, bottom] {
            // Sample mid-drag too. A release may hide a stale viewport by
            // triggering a new frame with the correct crop.
            pointer.motion(time + 230, 0., -48.);
            sync()?;
            capture([x - grip[0], y - grip[1] - 48])?;
            pointer.motion(time + 260, 0., 48.);
            sync()?;
        }
        pointer.button(time + 280, 0x110, ButtonState::Released);
        sync()?;
        previous = [x - grip[0], y - grip[1]];
        let actual = origin()?;
        ensure!(
            actual == previous,
            "corner drag {i}: expected {previous:?}, got {actual:?}"
        );
        capture(actual)?;
        if [x, y] == [right, bottom] {
            // The bottom sliver is shorter than the menu. Open it, click
            // Close, then check that making room didn't move the portrait.
            pointer.button(time + 350, 0x111, ButtonState::Pressed);
            sync()?;
            pointer.button(time + 420, 0x111, ButtonState::Released);
            sync()?;
            let status = moeland::ipc::request(&["status".into()])?;
            let [mx, my, mw, mh]: [i32; 4] = serde_json::from_value(status["menu"].clone())?;
            ensure!(
                my >= 0 && my + mh <= h as i32 && mx >= 0 && mx + mw <= w as i32,
                "menu clipped at bottom"
            );
            ensure!(
                status["canvas_origin"] == serde_json::json!(previous),
                "menu moved the model"
            );
            pointer.motion_absolute(time + 490, (mx + mw - 27) as u32, (my + 23) as u32, w, h);
            sync()?;
            pointer.button(time + 560, 0x110, ButtonState::Pressed);
            sync()?;
            pointer.button(time + 630, 0x110, ButtonState::Released);
            sync()?;
            let after = moeland::ipc::request(&["status".into()])?;
            ensure!(
                after["menu"].is_null() && origin()? == previous,
                "closing menu changed position from {previous:?}: {after}"
            );
        }
    }
    println!("all four corners and re-grabs verified");
    Ok(())
}

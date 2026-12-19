use ksni::{MenuItem, Tray, menu::StandardItem};

pub struct Bunny;
fn send(command: &str) {
    if let Err(e) = moeland::ipc::request(&[command.into()]) {
        eprintln!("tray {command}: {e:#}")
    }
}
impl Tray for Bunny {
    fn id(&self) -> String {
        "moeland".into()
    }
    fn title(&self) -> String {
        "moeland".into()
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        send("restore")
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let mut pixels = Vec::with_capacity(32 * 32 * 4);
        for y in 0..32i32 {
            for x in -16..16i32 {
                let dx = x.abs();
                let ear = (dx - 6).pow(2) * 4 + (y - 9).pow(2);
                let head = x * x * 2 + (y - 20).pow(2) * 3;
                let color = if (dx - 5).pow(2) + (y - 20).pow(2) < 4 {
                    [255, 85, 53, 69]
                } else if (dx - 9).pow(2) + (y - 23).pow(2) < 5 || (head > 310 && ear < 28) {
                    [255, 251, 142, 165]
                } else if head < 310 || ear < 56 {
                    [255, 255, 250, 247]
                } else if head < 390 || ear < 80 {
                    [255, 170, 56, 97]
                } else {
                    [0; 4]
                };
                pixels.extend(color);
            }
        }
        vec![ksni::Icon {
            width: 32,
            height: 32,
            data: pixels,
        }]
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        [
            ("Show and unlock", "restore"),
            ("Pause", "pause"),
            ("Resume", "resume"),
            ("Click-through", "lock"),
            ("Hide", "hide"),
            ("Quit moeland", "quit"),
        ]
        .into_iter()
        .map(|(label, cmd)| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |_| send(cmd)),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
}

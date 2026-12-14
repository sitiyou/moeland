//! Only wl_pointer events inside the input region can touch the portrait.
use crate::{App, Placement};
use anyhow::Result;
use moeland_scene::{Contact, Scene};

enum Input {
    At([f32; 2], bool),
    Event(Contact),
}

#[derive(Default)]
pub struct Touch {
    press: Option<([f32; 2], bool)>,
    pending: Vec<Input>,
}
impl Touch {
    pub fn begin(&mut self, p: [f32; 2]) {
        self.press = Some((p, false));
        self.pending.push(Input::Event(Contact::Leave));
    }
    pub fn motion(&mut self, p: [f32; 2], prev: [f32; 2]) -> bool {
        let Some((start, moved)) = &mut self.press else {
            return true;
        };
        if !*moved && (p[0] - start[0]).hypot(p[1] - start[1]) <= 4. {
            return false;
        }
        *moved = true;
        self.pending.push(Input::Event(Contact::Drag([
            p[0] - prev[0],
            p[1] - prev[1],
        ])));
        true
    }
    pub fn release(&mut self, origin: [i32; 2]) {
        if let Some((p, false)) = self.press.take() {
            self.pending
                .push(Input::At(Placement::local(origin, p), true));
        }
        self.pending.push(Input::Event(Contact::Release));
    }
    pub fn leave(&mut self) {
        self.press = None;
        self.pending.push(Input::Event(Contact::Release));
    }
    pub fn hover(&mut self, xy: [f32; 2]) {
        self.pending.push(Input::At(xy, false));
    }
}
impl App {
    pub fn interact(&mut self, scene: &mut Scene, blocked: bool) -> Result<()> {
        let blocked = blocked || self.controls.is_open();
        scene.pose_mut().block_interactions(blocked);
        for input in self.touch.pending.drain(..) {
            if blocked || scene.pose().paused() {
                continue;
            }
            let event = match input {
                Input::At(p, tap) => {
                    match scene.contact_at(self.placement.canvas, self.controls.zoom().min(1.), p) {
                        Some((zone, _)) if tap => Contact::Tap(zone),
                        Some((zone, width)) => Contact::Hover(zone, p, width),
                        None => Contact::Leave,
                    }
                }
                Input::Event(e) => e,
            };
            scene.pose_mut().contact(event)?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jitter_is_a_tap_but_dragging_back_is_not() {
        let mut t = Touch::default();
        t.begin([20., 15.]);
        assert!(!t.motion([22., 14.], [20., 15.]));
        t.release([0, 0]);
        assert!(t.pending.iter().any(|e| matches!(e, Input::At(_, true))));
        t.pending.clear();
        t.begin([20., 15.]);
        assert!(t.motion([26., 15.], [20., 15.]));
        assert!(t.motion([20., 15.], [26., 15.]));
        t.release([0, 0]);
        assert!(!t.pending.iter().any(|e| matches!(e, Input::At(_, true))));
    }
}

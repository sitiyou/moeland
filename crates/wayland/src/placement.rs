use crate::SIZE;

#[derive(Default)]
pub struct Placement {
    pub work: [u32; 2],
    pub origin: [i32; 2],
    pub grab: Option<[f32; 2]>,
}

impl Placement {
    pub fn initial(work: [u32; 2]) -> Self {
        Self {
            work,
            origin: [
                work[0].saturating_sub(SIZE[0]) as i32,
                work[1].saturating_sub(SIZE[1]) as i32,
            ],
            grab: None,
        }
    }
    pub fn size(&self) -> [u32; 2] {
        [self.work[0].min(SIZE[0]), self.work[1].min(SIZE[1])]
    }
    // Sway keeps pointer coordinates relative to the layer at grab time.
    // Remember the starting offset so repeated events never compound a delta.
    pub fn begin(&mut self, [x, y]: [f32; 2]) {
        self.grab = Some([x - self.origin[0] as f32, y - self.origin[1] as f32]);
    }
    pub fn drag(&mut self, position: [f32; 2]) {
        if let Some(grab) = self.grab {
            let size = self.size();
            for i in 0..2 {
                self.origin[i] = ((position[i] - grab[i]).round() as i32)
                    .clamp(0, (self.work[i] - size[i]) as i32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewport_stays_in_work_area() {
        let mut placement = Placement::initial([900, 500]);
        assert_eq!(placement.size(), [420, 500]);
        placement.begin([12., 12.]);
        placement.drag([-800., 900.]);
        assert_eq!(placement.origin, [0, 0]);
        placement.drag([-340., 12.]);
        placement.drag([-340., 12.]);
        assert_eq!(placement.origin, [128, 0]);
        placement.drag([1200., 12.]);
        assert_eq!(placement.origin, [480, 0]);
    }
}

use crate::SIZE;

#[derive(Default)]
pub struct Placement {
    pub work: [u32; 2],
    pub origin: [i32; 2],
    grab: Option<Grab>,
}

enum Grab {
    AwaitingPosition,
    Offset([f32; 2]),
}

impl Placement {
    pub fn initial(work: [u32; 2]) -> Self {
        let mut placement = Self {
            work,
            ..Default::default()
        };
        placement.origin = placement.limit();
        placement
    }

    pub fn size(&self) -> [u32; 2] {
        [self.work[0].min(SIZE[0]), self.work[1].min(SIZE[1])]
    }

    fn limit(&self) -> [i32; 2] {
        let size = self.size();
        std::array::from_fn(|i| (self.work[i] - size[i]) as i32)
    }

    pub fn resize(&mut self, work: [u32; 2]) {
        self.work = work;
        let limit = self.limit();
        self.origin = std::array::from_fn(|i| self.origin[i].min(limit[i]));
    }

    /// Pointer events always belong to the fixed work-area surface.
    pub fn local(&self, point: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| point[i] - self.origin[i] as f32)
    }

    pub fn dragging(&self) -> bool {
        self.grab.is_some()
    }

    pub fn begin(&mut self, point: [f32; 2]) {
        // Hyprland can send (-1, -1) on enter before the first real motion.
        self.grab = Some(if point.iter().any(|&v| v < 0.) {
            Grab::AwaitingPosition
        } else {
            Grab::Offset(self.local(point))
        });
    }

    pub fn drag(&mut self, point: [f32; 2]) {
        match self.grab {
            Some(Grab::Offset(offset)) => {
                let limit = self.limit();
                self.origin = std::array::from_fn(|i| {
                    ((point[i] - offset[i]).round() as i32).clamp(0, limit[i])
                });
            }
            Some(Grab::AwaitingPosition) => self.begin(point),
            None => (),
        }
    }

    pub fn end(&mut self) {
        self.grab = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_grab_point_through_reversals_and_repeated_drags() {
        let mut placement = Placement::initial([1280, 720]);
        placement.begin([1070., 360.]);
        for point in [
            [1032., 344.],
            [994., 328.],
            [956., 312.],
            [918., 296.],
            [880., 280.],
            [943., 325.],
            [943., 325.],
        ] {
            placement.drag(point);
            assert_eq!(placement.local(point), [210., 240.]);
        }
        placement.end();
        placement.drag([0., 0.]);
        assert_eq!(placement.origin, [733, 85]);
        placement.begin([800.25, 270.75]);
        placement.drag([680.25, 250.75]);
        assert_eq!(placement.origin, [613, 65]);
    }

    #[test]
    fn viewport_stays_in_work_area() {
        let mut placement = Placement::initial([900, 500]);
        assert_eq!(placement.size(), [420, 500]);
        placement.begin([492., 12.]);
        placement.drag([-800., 900.]);
        assert_eq!(placement.origin, [0, 0]);
        placement.drag([140., 12.]);
        assert_eq!(placement.origin, [128, 0]);
        placement.drag([1200., 12.]);
        assert_eq!(placement.origin, [480, 0]);
        placement.resize([500, 400]);
        assert_eq!(placement.origin, [80, 0]);
    }

    #[test]
    fn invalid_enter_does_not_pull_model_to_cursor() {
        let mut p = Placement::initial([1280, 720]);
        p.begin([-1., -1.]);
        p.drag([1020., 345.]);
        assert_eq!(p.origin, [860, 120]);
        p.drag([1000., 325.]);
        assert_eq!(p.origin, [840, 100]);
    }
}

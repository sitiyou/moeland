use crate::SIZE;
use moeland_scene::Camera;
use moeland_viewer::Controls;

#[derive(Default)]
pub struct Placement {
    pub work: [u32; 2],
    // Full canvas in output coordinates, before viewport clipping.
    pub origin: [i32; 2],
    pub canvas: [u32; 2],
    grab: Option<Grab>,
    panel: Panel,
    // Remember the unclamped centre, including half-pixel positions. Zooming
    // against a screen edge then back out must restore the original location.
    center2: [i32; 2],
    // Only a deliberate drag may opt an axis out of fitting on zoom.
    overflow: [bool; 2],
}

pub struct Frame {
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub camera: Camera,
    pub panel: Option<[i32; 2]>,
}

#[derive(Default)]
struct Panel {
    // Never replace the preferred offset when the output temporarily clips it.
    offset: [i32; 2],
    manual: bool,
    realign: bool,
    last_click: Option<(u32, [f32; 2])>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Model,
    Title,
    Control,
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= 4.
}

enum Grab {
    Title {
        start: [f32; 2],
        offset: [f32; 2],
        moved: bool,
    },
    AwaitingPosition,
    Offset([f32; 2]),
}

impl Placement {
    pub fn initial(work: [u32; 2]) -> Self {
        let mut placement = Self {
            work,
            canvas: Self::base(work),
            ..Default::default()
        };
        placement.origin = placement.limit();
        placement.remember_center();
        placement
    }

    fn base(work: [u32; 2]) -> [u32; 2] {
        std::array::from_fn(|i| work[i].min(SIZE[i]))
    }

    /// The virtual canvas can be larger than the output. Allocate only
    /// one output's worth of pixels and pan over the rest in the projection.
    pub fn size(&self) -> [u32; 2] {
        std::array::from_fn(|i| self.canvas[i].min(self.work[i]))
    }

    pub fn viewport_origin(&self) -> [i32; 2] {
        let limit = self.limit();
        std::array::from_fn(|i| {
            // Pan within the oversized canvas first. Only the remaining
            // displacement moves the rendered surface past the output edge.
            let pan = self.origin[i].clamp(limit[i].min(0), 0);
            self.origin[i] - pan
        })
    }

    pub fn camera(&self, zoom: f32) -> Camera {
        let size = self.size();
        let view = self.viewport_origin();
        Camera {
            extent: std::array::from_fn(|i| self.canvas[i] as f32 / size[i] as f32 * zoom.min(1.)),
            offset: std::array::from_fn(|i| {
                let displacement = self.origin[i] - view[i];
                (displacement as f32 + (self.canvas[i] - size[i]) as f32 * 0.5) / size[i] as f32
            }),
        }
    }

    fn limit(&self) -> [i32; 2] {
        std::array::from_fn(|i| self.work[i] as i32 - self.canvas[i] as i32)
    }

    fn remember_center(&mut self) {
        let limit = self.limit();
        self.overflow = std::array::from_fn(|i| !(0..=limit[i]).contains(&self.origin[i]));
        self.center2 = std::array::from_fn(|i| 2 * self.origin[i] + self.canvas[i] as i32);
    }

    pub fn resize(&mut self, work: [u32; 2], zoom: f32) {
        let base = Self::base(work);
        let size = std::array::from_fn(|i| (base[i] as f32 * zoom.max(1.)).round() as u32);
        if self.work == work && self.canvas == size {
            return;
        }
        self.work = work;
        self.canvas = size;
        let previous = self.origin;
        let limit = self.limit();
        self.origin = std::array::from_fn(|i| {
            let center = (self.center2[i] - size[i] as i32) / 2;
            if self.overflow[i] {
                self.constrain(i, center)
            } else if limit[i] < 0 {
                limit[i] / 2
            } else {
                center.clamp(0, limit[i])
            }
        });
        if let Some(Grab::Offset(offset)) = &mut self.grab {
            for i in 0..2 {
                offset[i] += (previous[i] - self.origin[i]) as f32;
            }
        }
    }

    /// Pointer events always belong to the fixed full-output surface.
    pub fn local(origin: [i32; 2], point: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| point[i] - origin[i] as f32)
    }

    pub fn dragging(&self) -> bool {
        self.grab.is_some()
    }

    pub fn dragging_model(&self) -> bool {
        matches!(self.grab, Some(Grab::Offset(_) | Grab::AwaitingPosition))
    }

    fn center(&self) -> [i32; 2] {
        [0, 1].map(|i| self.origin[i] + self.canvas[i] as i32 / 2)
    }

    fn clamp_panel(&self, position: [i32; 2]) -> [i32; 2] {
        [0, 1].map(|i| {
            position[i].clamp(
                0,
                (self.work[i] as i32 - Controls::DESKTOP_MENU_SIZE[i]).max(0),
            )
        })
    }

    pub fn panel_origin(&self) -> [i32; 2] {
        let center = self.center();
        self.clamp_panel([0, 1].map(|i| center[i] + self.panel.offset[i]))
    }

    fn attach(&mut self, position: [i32; 2]) {
        let center = self.center();
        self.panel.offset = [0, 1].map(|i| position[i] - center[i]);
    }

    pub fn reset_panel(&mut self) {
        self.grab = None;
        self.panel = Panel::default();
    }

    pub fn open_panel(&mut self, visible: &[[i32; 4]]) -> bool {
        self.panel.last_click = None;
        if !self.panel.manual {
            let Some(position) = self.panel_position(visible) else {
                return false;
            };
            self.attach(position);
        }
        self.panel.realign = false;
        true
    }

    pub fn request_alignment(&mut self) {
        self.panel.realign = !self.panel.manual;
    }

    pub fn needs_alignment(&self) -> bool {
        self.panel.realign && !self.dragging()
    }

    pub fn hit(&self, point: [f32; 2], open: bool) -> Hit {
        let local = Self::local(self.panel_origin(), point);
        let inside = |size: [i32; 2]| (0..2).all(|i| local[i] >= 0. && local[i] < size[i] as f32);
        if !open || !inside(Controls::DESKTOP_MENU_SIZE) {
            Hit::Model
        } else if inside(Controls::DESKTOP_TITLE_SIZE) {
            Hit::Title
        } else {
            Hit::Control
        }
    }

    pub fn begin_title(&mut self, point: [f32; 2]) {
        self.grab = Some(Grab::Title {
            start: point,
            offset: Self::local(self.panel_origin(), point),
            moved: false,
        });
    }

    pub fn release(&mut self, time: u32) {
        match self.grab.take() {
            Some(Grab::Title {
                start,
                moved: false,
                ..
            }) => {
                if self.panel.last_click.take().is_some_and(|(last, point)| {
                    time.wrapping_sub(last) <= 400 && near(point, start)
                }) {
                    self.panel.manual = false;
                    self.request_alignment();
                } else {
                    self.panel.last_click = Some((time, start));
                }
            }
            Some(Grab::Title { .. }) | None => (),
            Some(_) => self.request_alignment(),
        }
    }

    pub fn begin(&mut self, point: [f32; 2]) {
        self.panel.last_click = None;
        // A compositor may send negative coordinates on enter before the first real motion.
        self.grab = Some(if point.iter().any(|&v| v < 0.) {
            Grab::AwaitingPosition
        } else {
            Grab::Offset(Self::local(self.origin, point))
        });
    }

    pub fn drag(&mut self, point: [f32; 2]) {
        match self.grab {
            Some(Grab::Title {
                start,
                offset,
                moved,
            }) => {
                if !moved && near(start, point) {
                    return;
                }
                self.grab = Some(Grab::Title {
                    start,
                    offset,
                    moved: true,
                });
                let position = [0, 1].map(|i| (point[i] - offset[i]).round() as i32);
                self.attach(self.clamp_panel(position));
                self.panel.manual = true;
                self.panel.realign = false;
                self.panel.last_click = None;
            }
            Some(Grab::Offset(offset)) => {
                self.origin = std::array::from_fn(|i| {
                    self.constrain(i, (point[i] - offset[i]).round() as i32)
                });
                self.remember_center();
            }
            Some(Grab::AwaitingPosition) => self.begin(point),
            None => (),
        }
    }

    // Keep some overlap even when the compositor delivers motion outside
    // the output. A fully occluded surface may stop receiving frame callbacks.
    fn constrain(&self, axis: usize, value: i32) -> i32 {
        value.clamp(1 - self.canvas[axis] as i32, self.work[axis] as i32 - 1)
    }

    /// Use the last visible input silhouette, already clipped to the output.
    /// Take this measurement once so a preview cannot move its own button.
    fn panel_position(&self, visible: &[[i32; 4]]) -> Option<[i32; 2]> {
        const GAP: i32 = 16;
        let [width, height] = self.work.map(|v| v as i32);
        let [w, h] = Controls::DESKTOP_MENU_SIZE;
        let center = self.origin[1] + self.canvas[1] as i32 / 2;
        let y = (center - h / 2).clamp(0, (height - h).max(0));
        // Ignore hair or clothing beyond the panel's vertical span. For a
        // disconnected silhouette the entire panel may lie in an empty band.
        let span = |band_only: bool| {
            visible
                .iter()
                .filter(|[_, top, _, rh]| !band_only || *top < y + h + GAP && top + rh > y - GAP)
                .map(|[x, _, rw, _]| (*x, x + rw))
                .reduce(|(l, r), (x, end)| (l.min(x), r.max(end)))
        };
        let (left, right) = span(true).or_else(|| span(false))?;
        // Prefer the right even if the gap has to shrink. Compare free
        // space only when neither side can fit the panel without overlap.
        let right_space = width - right;
        let x = if right_space >= w || right_space >= left {
            right + GAP
        } else {
            left - w - GAP
        };
        Some([x.clamp(0, (width - w).max(0)), y])
    }

    /// Fit the visible model and its panel in a single buffer. Changing the
    /// panel never changes the model's anchor, scale or off-screen crop.
    pub fn frame(&self, zoom: f32, panel_open: bool) -> Frame {
        let view = self.viewport_origin();
        let size = self.size();
        if !panel_open {
            return Frame {
                origin: view,
                size,
                camera: self.camera(zoom),
                panel: None,
            };
        }
        let panel = self.panel_origin();
        let work = self.work.map(|v| v as i32);
        let [w, h] = Controls::DESKTOP_MENU_SIZE;
        // A fixed viewport during a grab avoids reallocating the swap chain
        // and alpha mask for every pointer event. Crop again on release.
        let (origin, size) = if self.dragging() {
            ([0, 0], self.work)
        } else {
            let origin = [0, 1].map(|i| view[i].max(0).min(panel[i]));
            let size = [0, 1].map(|i| {
                let end = (view[i] + size[i] as i32).max(panel[i] + [w, h][i]);
                (end.min(work[i]) - origin[i]) as u32
            });
            (origin, size)
        };
        let camera = Camera {
            extent: [0, 1].map(|i| self.canvas[i] as f32 / size[i] as f32 * zoom.min(1.)),
            offset: [0, 1].map(|i| {
                ((self.origin[i] - origin[i]) as f32 + self.canvas[i] as f32 / 2.) / size[i] as f32
                    - 0.5
            }),
        };
        Frame {
            origin,
            size,
            camera,
            panel: Some([0, 1].map(|i| panel[i] - origin[i])),
        }
    }

    /// Set a saved desktop framing without moving the pointer.
    pub fn place(&mut self, origin: [i32; 2], zoom: f32) -> anyhow::Result<()> {
        let mut next = Self::initial(self.work);
        next.resize(self.work, zoom);
        anyhow::ensure!(
            (0..2).all(|i| next.constrain(i, origin[i]) == origin[i]),
            "canvas must intersect the output"
        );
        next.origin = origin;
        next.remember_center();
        *self = next;
        Ok(())
    }

    pub fn restore(&mut self) {
        self.end();
        self.request_alignment();
        if self.overflow.contains(&true) {
            let limit = self.limit();
            self.origin = std::array::from_fn(|i| {
                if limit[i] < 0 {
                    limit[i] / 2
                } else {
                    self.origin[i].clamp(0, limit[i])
                }
            });
            self.remember_center();
        }
    }

    /// Transparent padding cannot serve as a handle. Move by the smallest
    /// distance that brings a real hit rectangle in reach, including at corners.
    pub fn keep_reachable(&mut self, mask: &[[i32; 4]]) {
        if self.dragging() || !self.overflow.contains(&true) {
            return;
        }
        let view = self.viewport_origin();
        let mut best = i64::MAX;
        let mut origin = self.origin;
        for rect in mask {
            let candidate: [i32; 2] = std::array::from_fn(|i| {
                let work = self.work[i] as i32;
                let inset = 24.min((work - 1) / 2);
                let first = rect[i];
                let last = first + rect[i + 2] - 1;
                // The GPU mask is local to the viewport, not the virtual canvas.
                self.origin[i] + (view[i].clamp(inset - last, work - 1 - inset - first) - view[i])
            });
            let distance = (0..2)
                .map(|i| i64::from(candidate[i] - self.origin[i]).pow(2))
                .sum::<i64>();
            // A little hysteresis prevents breathing or a moving lock of
            // hair near the edge from nudging the whole model every frame.
            if distance <= 8 * 8 {
                return;
            }
            if distance < best {
                best = distance;
                origin = candidate;
            }
        }
        if origin != self.origin {
            self.origin = origin;
            self.remember_center();
        }
    }

    pub fn end(&mut self) {
        if self.dragging() {
            self.request_alignment();
        }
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
            assert_eq!(Placement::local(placement.origin, point), [210., 240.]);
        }
        placement.end();
        placement.drag([0., 0.]);
        assert_eq!(placement.origin, [733, 85]);
        placement.begin([800.25, 270.75]);
        placement.drag([680.25, 250.75]);
        assert_eq!(placement.origin, [613, 65]);
    }

    #[test]
    fn drag_follows_the_grab_across_every_edge_even_on_a_full_height_canvas() {
        let mut p = Placement::initial([900, 500]);
        assert_eq!(p.size(), [420, 500]);
        p.begin([690., 250.]);
        for point in [[0., 0.], [899., 499.], [899., 0.], [0., 499.]] {
            p.drag(point);
            assert_eq!(Placement::local(p.origin, point), [210., 250.]);
        }
        p.end();
        assert_eq!(p.origin, [-210, 249]);
        p.begin([0., 499.]);
        p.drag([400., 250.]);
        p.end();
        assert_eq!(p.origin, [190, 0]);
    }

    #[test]
    fn keep_a_real_hit_target_at_a_corner_even_with_transparent_padding() {
        let mut p = Placement::initial([900, 500]);
        p.begin([690., 250.]);
        p.drag([-800., 900.]);
        let mask = [[80, 60, 200, 20], [180, 200, 80, 30]];
        p.keep_reachable(&mask);
        assert_eq!(p.origin, [-419, 499]); // still dragging
        p.end();
        p.keep_reachable(&[]);
        assert_eq!(p.origin, [-419, 499]);
        p.keep_reachable(&mask);
        assert_eq!(p.origin, [-255, 415]);
        assert_eq!(Placement::local(p.origin, [24., 475.]), [279., 60.]);
        p.keep_reachable(&mask);
        assert_eq!(p.origin, [-255, 415]);
        assert!(p.open_panel(&[[0, 475, 25, 20]]));
        let frame = p.frame(1., true);
        assert_eq!(frame.origin, [0, 500 - Controls::DESKTOP_MENU_SIZE[1]]);
        assert_eq!(frame.panel.unwrap(), [41, 0]);
        assert_eq!(p.origin, [-255, 415]);
        p.restore();
        assert_eq!(p.origin, [0, 0]);
    }

    #[test]
    fn panel_uses_only_visible_pixels_next_to_it_and_realigns_on_zoom() {
        let mut p = Placement::initial([1280, 1000]);
        p.resize(p.work, 1.61051);
        p.origin = [-186, -16];
        assert!(p.open_panel(&[[0, 450, 344, 12], [0, 850, 490, 4]]));
        let frame = p.frame(1.61051, true);
        assert_eq!(frame.origin, [0, 0]);
        assert_eq!(frame.panel, Some([360, 271]));
        p.resize(p.work, 2.);
        assert!(p.open_panel(&[[0, 450, 425, 12]]));
        let frame = p.frame(2., true);
        assert_eq!(frame.origin[0] + frame.panel.unwrap()[0], 441);
        assert_eq!(p.panel_position(&[]), None);
    }

    #[test]
    fn title_drag_preserves_the_preferred_offset_until_double_click() {
        let mut p = Placement::initial([1280, 900]);
        let mask = [[972, 404, 196, 300]];
        assert!(p.open_panel(&mask));
        assert_eq!(p.hit([712., 426.], true), Hit::Title);
        assert_eq!(p.hit([929., 426.], true), Hit::Control); // close
        assert_eq!(p.hit([712., 466.], true), Hit::Control); // tabs
        assert_eq!(p.hit([1010., 480.], true), Hit::Model);
        p.begin_title([712.25, 426.]);
        p.drag([610.25, 386.]);
        p.release(50);
        assert_eq!(p.panel_origin(), [566, 364]);
        assert_eq!(p.origin, [860, 300]);
        p.begin([1010., 480.]);
        p.drag([150., 60.]);
        p.release(100);
        assert_eq!(p.panel_origin(), [0, 0]);
        assert!(!p.needs_alignment());
        p.begin([150., 60.]);
        p.drag([1010., 480.]);
        p.release(150);
        assert!(p.open_panel(&mask)); // close and reopen
        assert_eq!(p.panel_origin(), [566, 364]);
        for t in [200, 800, 1000] {
            p.begin_title([610., 386.]);
            p.drag([612., 387.]);
            p.release(t);
            assert_eq!(p.needs_alignment(), t == 1000);
        }
        assert!(p.open_panel(&mask));
        assert_eq!(p.panel_origin(), [668, 404]);
    }

    #[test]
    fn panel_prefers_right_when_it_fits_even_if_the_left_has_more_space() {
        let p = Placement::initial([1280, 900]);
        let position = |right| p.panel_position(&[[660, 404, right - 660, 300]]).unwrap()[0];
        assert_eq!(position(920), 936); // 360 free on the right, 660 on the left
        assert_eq!(position(984), 992); // reduce the gap to eight pixels
        assert_eq!(position(992), 992); // exact fit
        assert_eq!(position(993), 356); // only the left fits
    }

    #[test]
    fn panel_uses_transparent_padding_and_stays_inside_narrow_outputs() {
        let mut p = Placement::initial([1280, 900]);
        assert!(p.open_panel(&[[972, 404, 196, 300]]));
        assert_eq!(p.panel_origin(), [668, 404]);
        let frame = p.frame(1., true);
        assert_eq!(frame.origin, [668, 300]);
        assert_eq!(frame.panel, Some([0, 104]));
        let small = Placement::initial([500, 500]);
        assert_eq!(
            small.panel_position(&[[60, 150, 350, 240]]),
            Some([212, 54])
        );
        assert_eq!(small.panel_position(&[[90, 150, 350, 240]]), Some([0, 54]));
        assert_eq!(
            small.panel_position(&[[75, 150, 350, 240]]),
            Some([212, 54])
        );
    }

    #[test]
    fn zoom_preserves_overhang_only_on_the_axis_dragged_outside() {
        let work = [1280, 900];
        let mut p = Placement::initial(work);
        p.begin([1070., 540.]);
        p.drag([130., 540.]);
        p.end();
        assert_eq!(p.origin, [-80, 300]);
        p.resize(work, 1.1);
        assert_eq!(p.origin, [-101, 240]);
        p.resize(work, 1.);
        assert_eq!(p.origin, [-80, 300]);
        p.restore();
        p.resize(work, 1.1);
        assert_eq!(p.origin, [0, 240]);
    }

    #[test]
    fn zoom_expands_the_canvas_without_moving_a_free_center() {
        let work = [2560, 1399];
        let mut p = Placement::initial(work);
        p.begin([2350., 1039.]);
        p.drag([1184., 897.]);
        p.end();
        assert_eq!(p.origin, [974, 657]);
        p.resize(work, 1.1);
        assert_eq!(p.size(), [462, 660]);
        assert_eq!(p.origin, [953, 627]);
        p.resize(work, 1.1_f32.powi(7));
        assert_eq!(p.size(), [818, 1169]);
        assert_eq!(p.origin, [775, 230]);
        p.resize(work, 1399. / 600.);
        assert_eq!(p.size(), [979, 1399]);
        assert_eq!(p.origin[1], 0);
        p.resize(work, 1.);
        assert_eq!(p.origin, [974, 657]);
        p.resize(work, 0.5);
        assert_eq!(p.size(), SIZE);
    }

    #[test]
    fn oversized_canvas_pans_without_growing_the_buffer_or_losing_the_grab() {
        let work = [1280, 900];
        let mut p = Placement::initial(work);
        p.resize(work, 10.);
        assert_eq!(p.canvas, [4200, 6000]);
        assert_eq!(p.size(), work);
        assert_eq!(p.camera(10.).offset, [0., 0.]);
        p.begin([640., 450.]);
        p.drag([960., 225.]);
        assert_eq!(p.viewport_origin(), [0, 0]);
        assert_eq!(p.camera(10.).offset, [0.25, -0.25]);
        assert_eq!(Placement::local(p.origin, [960., 225.]), [2100., 3000.]);
        p.end();
        p.restore();
        assert_eq!(p.camera(10.).offset, [0., 0.]);
        p.resize(work, 1.);
        assert_eq!(p.origin, [430, 150]);
    }

    #[test]
    fn zoom_past_one_then_both_axes_and_back_preserves_the_original_anchor() {
        let work = [1280, 900];
        let mut p = Placement::initial(work);
        p.resize(work, 2.);
        assert_eq!(p.size(), [840, 900]);
        assert_eq!(p.camera(2.).extent, [1., 1200. / 900.]);
        assert_eq!(p.viewport_origin(), [440, 0]);
        p.resize(work, 10.);
        assert_eq!(p.viewport_origin(), [0, 0]);
        p.resize(work, 1.);
        assert_eq!(p.origin, [860, 300]);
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

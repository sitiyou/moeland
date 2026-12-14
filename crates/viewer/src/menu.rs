use crate::Viewport;
use egui::{
    Align2, Color32 as Color, Context, Event, FontId, FullOutput, Painter, Pos2, RawInput, Rect,
    Sense, Stroke, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    ZoomIn,
    ZoomOut,
    Reset,
    Playback,
    Close,
    Quit,
}

const ITEMS: &[(&str, Action)] = &[
    ("Zoom in", Action::ZoomIn),
    ("Zoom out", Action::ZoomOut),
    ("Fit model", Action::Reset),
    ("Pause", Action::Playback),
    ("Close menu", Action::Close),
    ("Quit moeland", Action::Quit),
];

#[derive(Default)]
pub struct Controls {
    context: Context,
    position: Option<Pos2>,
    events: Vec<Event>,
    steps: i32,
    surface_zoom_limit: Option<f32>,
    bounds: Option<[i32; 4]>,
    action_hovered: bool,
    pub quit: bool,
    pub hidden: bool,
    pub catalog: crate::Catalog,
}

const fn menu_size(rows: usize) -> [i32; 2] {
    [212, 62 + 36 * rows as i32]
}

impl Controls {
    pub const DESKTOP_MENU_SIZE: [i32; 2] = menu_size(ITEMS.len());

    /// Keep the panel in the part of the canvas visible on the desktop.
    pub fn constrain_menu(&mut self, origin: [i32; 2], work: [u32; 2]) {
        if let Some(pos) = &mut self.position {
            for i in 0..2 {
                let start = -origin[i] as f32;
                let span = (work[i] as i32 - Self::DESKTOP_MENU_SIZE[i]).max(0);
                pos[i] = pos[i].clamp(start, start + span as f32);
            }
        }
    }

    pub fn font(&self, bytes: Vec<u8>, index: u32) {
        let mut fonts = egui::FontDefinitions::default();
        let mut font = egui::FontData::from_owned(bytes);
        font.index = index;
        fonts.font_data.insert("system".into(), font.into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("system".into());
        self.context.set_fonts(fonts);
    }
    pub fn steps(&self) -> i32 {
        self.steps
    }
    pub fn set_steps(&mut self, steps: i32) {
        self.steps = steps.clamp(-10, 12);
        // Keep at most one partial step at the work-area limit, so one
        // downward scroll always shrinks the model even after a long scroll.
        if let Some(limit) = self.surface_zoom_limit {
            while self.steps > 0 && 1.1_f32.powi(self.steps - 1) >= limit {
                self.steps -= 1;
            }
        }
    }
    pub fn reset_view(&mut self) {
        self.steps = 0;
        self.close();
    }
    pub fn close(&mut self) {
        self.catalog.home();
        self.position = None;
        self.bounds = None;
        self.events.clear();
    }

    /// The desktop host grows the surface itself above 100%. An embedded
    /// canvas keeps its host-defined size and uses camera zoom throughout.
    pub fn set_surface_zoom_limit(&mut self, limit: f32) {
        self.surface_zoom_limit = Some(limit);
        self.set_steps(self.steps);
    }

    pub fn zoom(&self) -> f32 {
        let zoom = 1.1_f32.powi(self.steps);
        self.surface_zoom_limit
            .map_or(zoom, |limit| zoom.min(limit))
    }

    pub(crate) fn camera_zoom(&self) -> f32 {
        if self.surface_zoom_limit.is_some() {
            self.zoom().min(1.)
        } else {
            self.zoom()
        }
    }

    pub fn scroll(&mut self, up: bool) {
        if self.is_open() && self.catalog.scroll(up) {
            return;
        }
        self.set_steps(self.steps + if up { 1 } else { -1 });
    }

    pub fn menu(&mut self, x: f32, y: f32) {
        self.catalog.home();
        self.position = if self.position.is_some() {
            None
        } else {
            Some(pos2(x, y))
        };
    }

    pub fn pointer(&mut self, x: f32, y: f32, pressed: Option<bool>) {
        if self.position.is_none() {
            return;
        }
        let pos = pos2(x, y);
        self.events.push(Event::PointerMoved(pos));
        if let Some(pressed) = pressed {
            self.events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
    }

    pub fn pointer_gone(&mut self) -> bool {
        if !self.is_open() {
            return false;
        }
        self.events.push(Event::PointerGone);
        true
    }

    pub fn menu_action_hovered(&self) -> bool {
        self.is_open() && self.action_hovered
    }

    pub fn menu_bounds(&self) -> Option<[i32; 4]> {
        self.bounds
    }

    pub fn is_open(&self) -> bool {
        self.position.is_some()
    }

    pub(crate) fn layout(
        &mut self,
        viewport: Viewport,
        desktop: bool,
        paused: &mut bool,
    ) -> FullOutput {
        let [width, height] = viewport.logical;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32));
        let mut input = RawInput {
            screen_rect: Some(screen),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(viewport.scale);
        let mut action = None;
        let mut bounds = None;
        let zoom = self.zoom();
        let mut output = self.context.run_ui(input, |ui| {
            let Some(origin) = self.position else { return };
            let count = ITEMS.len() - usize::from(!desktop);
            let [width, height] = menu_size(count);
            let size = vec2(width as f32, height as f32);
            let min = origin.min(screen.max - size).max(Pos2::ZERO);
            let panel = Rect::from_min_size(min, size);
            bounds = Some([min.x as i32, min.y as i32, size.x as i32, size.y as i32]);
            let painter = ui.painter();
            let blush = Color::from_rgb(255, 228, 235);
            painter.rect_filled(
                panel.translate(vec2(0., 3.)),
                18,
                Color::from_black_alpha(30),
            );
            painter.rect_filled(panel, 18, Color::from_rgb(255, 250, 247));
            painter.rect_stroke(panel, 18, Stroke::new(1.5, blush), egui::StrokeKind::Inside);
            if ui.input(|i| {
                i.pointer.primary_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| !panel.contains(p))
            }) {
                action = Some(Action::Close);
            }
            if desktop && self.catalog.show(ui, min) {
                return;
            }
            bunny(painter, min + vec2(28., 29.));
            painter.text(
                min + vec2(49., 25.),
                Align2::LEFT_CENTER,
                "moeland",
                FontId::proportional(18.),
                INK,
            );
            if !desktop || self.catalog.is_empty() {
                let badge = Rect::from_center_size(min + vec2(172., 26.), vec2(54., 24.));
                painter.rect_filled(badge, 12, blush);
                painter.text(
                    badge.center(),
                    Align2::CENTER_CENTER,
                    format!("{:.0}%", zoom * 100.),
                    FontId::proportional(13.),
                    BERRY,
                );
            } else {
                painter.text(
                    min + vec2(89., 39.),
                    Align2::CENTER_CENTER,
                    format!("{:.0}%", zoom * 100.),
                    FontId::proportional(10.),
                    BERRY,
                );
            }
            painter.line_segment(
                [min + vec2(16., 48.), min + vec2(196., 48.)],
                Stroke::new(1., blush),
            );
            for (index, &(label, item)) in ITEMS[..count].iter().enumerate() {
                let label = if desktop && !self.catalog.is_empty() {
                    match item {
                        Action::ZoomIn => "放大",
                        Action::ZoomOut => "缩小",
                        Action::Reset => "适应画面",
                        Action::Playback => {
                            if *paused {
                                "继续播放"
                            } else {
                                "暂停播放"
                            }
                        }
                        Action::Close => "收起菜单",
                        Action::Quit => "退出 moeland",
                    }
                } else if item == Action::Playback && *paused {
                    "Resume"
                } else {
                    label
                };
                let rect =
                    Rect::from_min_size(min + vec2(9., 54. + index as f32 * 36.), vec2(194., 34.));
                let response = ui.interact(rect, ui.id().with(index), Sense::click());
                if button_hovered(ui, rect) {
                    painter.rect_filled(rect, 10, blush);
                }
                let at = rect.left_center();
                icon(painter, at + vec2(20., 0.), item, *paused);
                painter.text(
                    at + vec2(40., 0.),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(15.),
                    if item == Action::Quit { BERRY } else { INK },
                );
                if response.clicked() {
                    action = Some(item);
                }
            }
        });
        if let Some(item) = action {
            match item {
                Action::ZoomIn => self.scroll(true),
                Action::ZoomOut => self.scroll(false),
                Action::Reset => self.steps = 0,
                Action::Playback => *paused = !*paused,
                Action::Quit => self.quit = true,
                Action::Close => {}
            }
            self.position = None;
            bounds = None;
            output.shapes.clear();
        }
        self.action_hovered = output.platform_output.cursor_icon == egui::CursorIcon::PointingHand;
        self.bounds = bounds;
        output
    }

    pub(crate) fn context(&self) -> &Context {
        &self.context
    }
}

// The panel can appear or change pages under a stationary pointer. egui's
// Response::hovered uses the previous frame, which can be stale while paused.
pub(super) fn button_hovered(ui: &egui::Ui, rect: Rect) -> bool {
    let hovered = ui.input(|i| i.pointer.hover_pos().is_some_and(|p| rect.contains(p)));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    hovered
}

pub(super) const INK: Color = Color::from_rgb(85, 53, 69);
pub(super) const BERRY: Color = Color::from_rgb(170, 56, 97);

fn bunny(p: &Painter, c: Pos2) {
    use egui::epaint::EllipseShape;
    let pink = Color::from_rgb(251, 142, 165);
    for sign in [-1., 1.] {
        let ear = c + vec2(5. * sign, -9.);
        p.add(EllipseShape::filled(ear, vec2(3.8, 8.), INK).with_angle(sign * 0.25));
        p.add(EllipseShape::filled(ear, vec2(2.5, 6.6), pink).with_angle(sign * 0.25));
    }
    p.add(EllipseShape::filled(c, vec2(13., 10.), INK));
    p.add(EllipseShape::filled(c, vec2(11.5, 8.5), Color::WHITE));
    for sign in [-1., 1.] {
        p.circle_filled(c + vec2(4.5 * sign, -0.8), 1.35, INK);
        p.circle_filled(c + vec2(7. * sign, 2.5), 1.7, pink);
        p.line_segment(
            [c + vec2(0., 1.), c + vec2(1.3 * sign, 2.3)],
            Stroke::new(1., INK),
        );
    }
}

fn icon(p: &Painter, c: Pos2, item: Action, paused: bool) {
    let stroke = Stroke::new(1.6, BERRY);
    let line = |x, y| p.line_segment([c - vec2(x, y), c + vec2(x, y)], stroke);
    match item {
        Action::ZoomIn | Action::ZoomOut => {
            p.circle_stroke(c, 8., stroke);
            line(3.6, 0.);
            if item == Action::ZoomIn {
                line(0., 3.6);
            }
        }
        Action::Playback if paused => {
            p.circle_stroke(c, 8., stroke);
            p.add(egui::Shape::convex_polygon(
                vec![c + vec2(-2., -4.), c + vec2(4., 0.), c + vec2(-2., 4.)],
                BERRY,
                Stroke::NONE,
            ));
        }
        Action::Playback => {
            p.circle_stroke(c, 8., stroke);
            for x in [-2., 2.] {
                p.line_segment([c + vec2(x, -3.), c + vec2(x, 3.)], stroke);
            }
        }
        Action::Close => {
            line(5., 5.);
            line(5., -5.);
        }
        Action::Reset => {
            for x in [-7., 7.] {
                for y in [-7., 7.] {
                    p.line_segment([c + vec2(x, y), c + vec2(x * 0.4, y)], stroke);
                    p.line_segment([c + vec2(x, y), c + vec2(x, y * 0.4)], stroke);
                }
            }
        }
        Action::Quit => {
            p.circle_stroke(c, 7., stroke);
            p.line_segment([c + vec2(0., -9.), c + vec2(0., -1.)], stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_reverses_immediately() {
        let mut state = Controls::default();
        state.scroll(true);
        assert!(state.zoom() > 1.);
        state.scroll(false);
        assert_eq!(state.zoom(), 1.);
    }

    #[test]
    fn desktop_zoom_uses_each_scale_once_and_reverses_at_the_limit() {
        let mut state = Controls::default();
        state.set_surface_zoom_limit(1.2);
        for _ in 0..10 {
            state.scroll(true);
        }
        assert_eq!(state.zoom(), 1.2);
        assert_eq!(state.camera_zoom(), 1.);
        state.scroll(false);
        assert_eq!(state.zoom(), 1.1);
        state.set_steps(-2);
        assert_eq!(state.camera_zoom(), state.zoom());
        let mut embedded = Controls::default();
        embedded.scroll(true);
        assert_eq!(embedded.camera_zoom(), 1.1);
    }

    #[test]
    fn playback_toggles_and_closes() {
        let mut state = Controls::default();
        let mut paused = false;
        for expected in [true, false] {
            state.menu(0., 0.);
            let _ = state.layout(
                Viewport {
                    logical: [400, 600],
                    scale: 1.,
                },
                true,
                &mut paused,
            );
            for pressed in [true, false] {
                state.pointer(90., 178., Some(pressed));
                let _ = state.layout(
                    Viewport {
                        logical: [400, 600],
                        scale: 1.,
                    },
                    true,
                    &mut paused,
                );
            }
            assert!(!state.is_open());
            assert_eq!(paused, expected);
        }
    }

    #[test]
    fn desktop_panel_fits_the_visible_part_of_a_moved_canvas() {
        for (origin, expected) in [
            ([-208, -322], [208, 322, 212, 278]),
            ([688, 222], [0, 0, 212, 278]),
        ] {
            let mut state = Controls::default();
            state.menu(210., 240.);
            state.constrain_menu(origin, [900, 500]);
            let _ = state.layout(
                Viewport {
                    logical: [420, 600],
                    scale: 1.,
                },
                true,
                &mut false,
            );
            assert_eq!(state.menu_bounds(), Some(expected));
        }
    }

    #[test]
    fn cursor_tracks_visible_buttons_even_when_paused() {
        let mut state = Controls::default();
        state
            .catalog
            .add("Models", vec![("First".into(), vec!["load".into()])]);
        let render = |state: &mut Controls| {
            let _ = state.layout(
                Viewport {
                    logical: [420, 600],
                    scale: 1.,
                },
                true,
                &mut true,
            );
        };
        // Clamping the menu can place its first row under a stationary pointer.
        state.menu(308., 392.);
        state.pointer(308., 392., None);
        render(&mut state);
        assert!(state.menu_action_hovered());
        state.pointer(280., 340., None);
        render(&mut state);
        assert!(!state.menu_action_hovered());
        for pressed in [None, Some(true), Some(false)] {
            state.pointer(380., 346., pressed);
            render(&mut state);
            assert!(state.menu_action_hovered());
        }
        render(&mut state);
        assert!(!state.menu_action_hovered());
        state.pointer(300., 388., None);
        render(&mut state);
        assert!(state.menu_action_hovered());
        assert!(state.pointer_gone());
        render(&mut state);
        assert!(!state.menu_action_hovered());
    }

    #[test]
    fn clamped_menu_accepts_click_in_both_hosts() {
        for desktop in [true, false] {
            let mut state = Controls::default();
            state.menu(399., 599.);
            let _ = state.layout(
                Viewport {
                    logical: [400, 600],
                    scale: 1.,
                },
                desktop,
                &mut false,
            );
            let y = if desktop { 393. } else { 429. };
            for pressed in [true, false] {
                state.pointer(310., y, Some(pressed));
                let _ = state.layout(
                    Viewport {
                        logical: [400, 600],
                        scale: 1.,
                    },
                    desktop,
                    &mut false,
                );
            }
            assert!(!state.is_open());
            assert!(state.menu_bounds().is_none());
            assert!(state.zoom() > 1.);
        }
    }
}

//! A persistent performance picker. The list only lays out visible rows.
use super::menu::{Action, BERRY, INK, bunny, button_hovered, icon};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Ui, vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const ROWS: usize = 6;
const BLUSH: Color32 = Color32::from_rgb(255, 228, 235);
const FAINT: Color32 = Color32::from_rgb(255, 240, 242);
const MUTED: Color32 = Color32::from_rgb(130, 91, 109);
const HOVER_DELAY: Duration = Duration::from_millis(180);
const OUTFIT_SWITCH: Duration = Duration::from_millis(80);
const OUTFIT_LEAVE: Duration = Duration::from_millis(120);

#[derive(Default)]
struct HoverPreview {
    target: Option<usize>,
    held: Option<usize>,
    deadline: Option<Instant>,
}

impl HoverPreview {
    fn visible(&self, now: Instant) -> Option<usize> {
        if self.deadline.is_some_and(|at| now < at) {
            self.held
        } else {
            self.target
        }
    }

    fn point_at(&mut self, target: Option<usize>, outfits: bool, now: Instant) {
        if self.target == target {
            return;
        }
        // Keep the last visible outfit through gaps and skipped buttons.
        let held = if outfits { self.visible(now) } else { None };
        let delay = match (held, target) {
            (a, b) if a == b => None,
            (None, Some(_)) => Some(HOVER_DELAY),
            (Some(_), Some(_)) => Some(OUTFIT_SWITCH),
            (_, None) => Some(OUTFIT_LEAVE),
        };
        *self = Self {
            target,
            held,
            deadline: delay.map(|delay| now + delay),
        };
    }
}

#[derive(Default)]
pub struct Catalog {
    groups: Vec<Group>,
    assigning: Option<Group>,
    active: usize,
    pending: Option<Vec<String>>,
    selected: Vec<String>,
    hover: HoverPreview,
    blocked: Option<usize>,
    pub repaint: bool,
    error: Option<String>,
    thumbnails: HashMap<String, Option<egui::TextureHandle>>,
}
struct Group {
    title: String,
    kind: Option<&'static str>,
    entries: Vec<(String, Vec<String>)>,
    row: usize,
    current_model: Option<usize>,
}
impl Group {
    fn columns(&self) -> usize {
        if self.current_model.is_some() {
            3
        } else if self.kind.is_some() {
            2
        } else {
            1
        }
    }
    fn rows(&self) -> usize {
        if self.current_model.is_some() {
            2
        } else {
            ROWS
        }
    }
    fn tab(&self) -> bool {
        self.kind.is_some() || self.current_model.is_some()
    }
    fn visible(&self) -> std::ops::Range<usize> {
        let start = self.row * self.columns();
        start..self.entries.len().min(start + self.rows() * self.columns())
    }
    fn max_row(&self) -> usize {
        self.entries
            .len()
            .div_ceil(self.columns())
            .saturating_sub(self.rows())
    }
}

impl Catalog {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn add(
        &mut self,
        title: &str,
        kind: Option<&'static str>,
        entries: Vec<(String, Vec<String>)>,
    ) {
        if !entries.is_empty() {
            self.groups.push(Group {
                title: title.to_owned(),
                kind,
                entries,
                row: 0,
                current_model: None,
            });
        }
    }

    pub fn add_models(&mut self, entries: Vec<(String, String)>, current: usize) {
        let entries = entries
            .into_iter()
            .map(|(label, id)| (label, vec!["load".into(), id]))
            .collect();
        let mut models = Group {
            title: "Models".into(),
            kind: None,
            entries,
            row: 0,
            current_model: Some(current),
        };
        models.row = (current / models.columns()).min(models.max_row());
        self.groups.push(models);
    }

    pub fn reopen(&mut self, mut next: Self) {
        for group in &mut next.groups {
            if let Some(old) = self.groups.iter().find(|g| g.title == group.title) {
                group.row = old.row.min(group.max_row());
            }
        }
        if let Some(old) = self.groups.get(self.active)
            && (old.tab()
                || matches!(
                    old.title.as_str(),
                    "Interaction settings" | "Customize interactions"
                ))
            && let Some(index) = next.groups.iter().position(|g| g.title == old.title)
        {
            next.active = index;
        }
        *self = next;
    }

    pub fn take(&mut self) -> Option<Vec<String>> {
        let cmd = self.pending.take()?;
        if cmd[0] == "assign" {
            let entries = self
                .groups
                .iter()
                .filter(|g| matches!(g.kind, Some("motion" | "expression")))
                .flat_map(|g| g.entries.iter())
                .map(|(label, entry)| {
                    (
                        label.clone(),
                        vec!["bind".into(), cmd[1].clone(), entry[1].clone()],
                    )
                })
                .collect();
            self.assigning = Some(Group {
                title: cmd[2].clone(),
                kind: Some("binding"),
                entries,
                row: 0,
                current_model: None,
            });
            self.repaint = true;
            self.hover = HoverPreview::default();
            self.blocked = None;
            return None;
        }
        Some(cmd)
    }

    pub fn home(&mut self) {
        self.assigning = None;
        self.hover = HoverPreview::default();
        self.blocked = None;
        self.error = None;
    }

    pub(crate) fn sync(&mut self, selected: &[&str]) {
        if !self
            .selected
            .iter()
            .map(String::as_str)
            .eq(selected.iter().copied())
        {
            self.selected = selected.iter().map(|id| id.to_string()).collect();
        }
    }

    pub fn report_error(&mut self, message: String) {
        self.blocked = self.hover.target.or(self.blocked);
        self.hover = HoverPreview::default();
        self.error = Some(message);
    }

    pub fn preview_delay(&self) -> Option<Duration> {
        self.hover.deadline?.checked_duration_since(Instant::now())
    }

    pub fn preview_id(&self) -> Option<&str> {
        let i = self.hover.visible(Instant::now())?;
        self.assigning
            .as_ref()
            .or_else(|| self.groups.get(self.active))?
            .entries
            .get(i)?
            .1
            .last()
            .map(String::as_str)
    }

    pub fn scroll(&mut self, up: bool) -> bool {
        if self.is_empty() {
            return false;
        }
        if let Some(g) = self
            .assigning
            .as_mut()
            .or_else(|| self.groups.get_mut(self.active))
        {
            let amount = if g.tab() { 1 } else { 3 };
            g.row = if up {
                g.row.saturating_sub(amount)
            } else {
                (g.row + amount).min(g.max_row())
            };
            self.hover
                .point_at(None, g.kind == Some("outfit"), Instant::now());
        }
        self.blocked = None;
        self.error = None;
        true
    }

    pub(super) fn show(&mut self, ui: &Ui, min: Pos2, zoom: f32, paused: bool) -> Option<Action> {
        let p = ui.painter();
        let rect = |x, y, w, h| Rect::from_min_size(min + vec2(x, y), vec2(w, h));
        let text = |r: Rect, s: &str, size: f32, color: Color32| {
            let font = FontId::proportional(size);
            let mut label = s.to_owned();
            while p
                .layout_no_wrap(label.clone(), font.clone(), color)
                .size()
                .x
                > r.width() - 6.
                && label.chars().count() > 2
            {
                label = label.trim_end_matches('…').to_owned();
                label.pop();
                label.push('…');
            }
            p.text(r.center(), Align2::CENTER_CENTER, label, font, color);
        };
        let button = |id: usize, r: Rect, label: &str, selected: bool| {
            let response =
                ui.interact(r, ui.id().with(("picker", self.active, id)), Sense::click());
            let hot = button_hovered(ui, r);
            p.rect_filled(
                r,
                9,
                if selected {
                    BERRY
                } else if hot {
                    BLUSH
                } else {
                    FAINT
                },
            );
            // Five tabs share the same width as four on models without outfits.
            let size = if r.width() < 50. { 12. } else { 14. };
            text(r, label, size, if selected { Color32::WHITE } else { INK });
            (response.clicked(), hot)
        };
        bunny(p, min + vec2(28., 26.));
        p.text(
            min + vec2(48., 23.),
            Align2::LEFT_CENTER,
            "moeland",
            FontId::proportional(18.),
            INK,
        );
        let close = rect(super::Controls::DESKTOP_TITLE_SIZE[0] as f32, 8., 32., 30.);
        if button_hovered(ui, close) {
            p.rect_filled(close, 12, BLUSH);
        }
        icon(p, close.center(), Action::Close, paused);
        if ui
            .interact(close, ui.id().with("close"), Sense::click())
            .clicked()
        {
            return Some(Action::Close);
        }
        let tabs = self.groups.iter().take_while(|g| g.tab()).count();
        let width = 266. / (tabs + 1) as f32;
        let mut switch = None;
        for i in 0..=tabs {
            let is_more = i == tabs;
            let label = if is_more {
                "More"
            } else {
                &self.groups[i].title
            };
            let r = rect(13. + width * i as f32, 47., width - 4., 30.);
            if button(i, r, label, i == self.active.min(tabs)).0 {
                switch = Some(if is_more { usize::MAX } else { i });
            }
        }
        let mut hover = None;
        let mut outfits = false;
        if let Some(group) = self
            .assigning
            .as_ref()
            .or_else(|| self.groups.get(self.active))
        {
            let n = group.entries.len();
            let cols = group.columns();
            let max_row = group.max_row();
            let mut row = group.row;
            let kind = group.kind;
            outfits = kind == Some("outfit");
            let rows = group.rows();
            let first = group.visible().start;
            let last = group.visible().end;
            let models = group.current_model.is_some();
            text(
                rect(147., 10., 92., 26.),
                &format!("{}–{} / {}", first + 1, last, n),
                12.,
                MUTED,
            );
            if max_row > 0 {
                let track = rect(265., 118., 20., 214.);
                let response =
                    ui.interact(track, ui.id().with("scrollbar"), Sense::click_and_drag());
                button_hovered(ui, track);
                let height = (track.height() * rows as f32 / (max_row + rows) as f32).max(18.);
                let span = track.height() - height;
                if (response.is_pointer_button_down_on() || response.clicked())
                    && let Some(at) = response.interact_pointer_pos()
                {
                    row = (((at.y - track.top() - height / 2.) / span).clamp(0., 1.)
                        * max_row as f32)
                        .round() as usize;
                }
                p.rect_filled(rect(273., 118., 4., 214.), 2, BLUSH);
                p.rect_filled(
                    rect(272., 118. + span * row as f32 / max_row as f32, 6., height),
                    3,
                    Color32::from_rgb(222, 122, 154),
                );
            }
            let cell = 254. / cols as f32;
            let step = 216. / rows as f32;
            if models {
                self.thumbnails.retain(|id, _| {
                    group.entries[first..last]
                        .iter()
                        .any(|(_, cmd)| &cmd[1] == id)
                });
            }
            for (slot, (label, cmd)) in group.entries[first..last].iter().enumerate() {
                let idx = first + slot;
                let r = rect(
                    13. + (slot % cols) as f32 * cell,
                    118. + (slot / cols) as f32 * step,
                    cell - 5.,
                    step - 4.,
                );
                let active =
                    kind.is_some() && cmd.get(1).is_some_and(|id| self.selected.contains(id));
                let current = group.current_model == Some(idx);
                let (clicked, hot) = button(
                    100 + idx,
                    r,
                    if models { "" } else { label },
                    active || current,
                );
                if models {
                    let photo = r.shrink(3.).with_max_y(r.bottom() - 24.);
                    let ink = if current { Color32::WHITE } else { INK };
                    match self.thumbnails.get(&cmd[1]) {
                        Some(Some(texture)) => portrait(p, photo, texture, hot),
                        Some(None) => text(photo, "Failed", 12., ink),
                        None => text(photo, "Loading…", 12., ink),
                    }
                    let name = label
                        .rsplit_once(" - ")
                        .map_or(label.as_str(), |(_, name)| name);
                    text(r.with_min_y(photo.bottom()), name, 13., ink);
                }
                if hot {
                    hover = Some(idx);
                }
                if clicked {
                    self.pending = Some(cmd.clone());
                    self.blocked = Some(idx);
                    self.error = None;
                }
            }
            let help = if let Some(idx) = hover {
                let label = &group.entries[idx].0;
                if kind.is_some() && self.blocked != Some(idx) {
                    format!("Preview · {label}")
                } else {
                    label.clone()
                }
            } else if models {
                "Hover to view · Click to switch".to_owned()
            } else if kind == Some("binding") {
                format!("{} · Pick a reaction", group.title)
            } else if kind.is_some() {
                "Hover to try · Click to apply".to_owned()
            } else {
                group.title.clone()
            };
            text(
                rect(9., 82., 183., 32.),
                self.error.as_deref().unwrap_or(&help),
                13.,
                MUTED,
            );
            if kind == Some("binding") {
                if button(20, rect(194., 83., 80., 28.), "Automatic", false).0
                    && let Some((_, cmd)) = group.entries.first()
                {
                    self.pending = Some(vec!["bind".into(), cmd[1].clone(), "default".into()]);
                }
            } else if let Some(kind) = kind {
                if button(20, rect(194., 83., 80., 28.), "Reset", false).0 {
                    self.pending = Some(vec!["stop".into(), kind.into()]);
                    self.error = None;
                }
            } else if let Some(index) = group.current_model {
                if button(20, rect(194., 83., 80., 28.), "Locate", false).0 {
                    row = (index / cols).min(max_row);
                }
            } else if button(20, rect(194., 83., 80., 28.), "Back", false).0 {
                switch = Some(usize::MAX);
            }
            if kind.is_none() {
                hover = None;
            }
            if row != group.row {
                self.assigning
                    .as_mut()
                    .unwrap_or(&mut self.groups[self.active])
                    .row = row;
                self.repaint = true;
                hover = None;
            }
        } else {
            text(
                rect(13., 82., 260., 30.),
                "Desktop and interactions",
                13.,
                MUTED,
            );
            for (i, group) in self.groups.iter().enumerate().skip(tabs) {
                if button(
                    40 + i,
                    rect(13., 118. + (i - tabs) as f32 * 36., 262., 32.),
                    &group.title,
                    false,
                )
                .0
                {
                    switch = Some(i);
                }
            }
            if button(55, rect(13., 298., 262., 32.), "Quit moeland", false).0 {
                return Some(Action::Quit);
            }
        }
        if self.blocked != hover {
            self.blocked = None;
        }
        if hover == self.blocked {
            hover = None;
        }
        if self.pending.is_some() {
            self.hover = HoverPreview::default();
        } else {
            self.hover.point_at(hover, outfits, Instant::now());
        }
        p.line_segment(
            [min + vec2(15., 342.), min + vec2(273., 342.)],
            egui::Stroke::new(1., BLUSH),
        );
        let mut action = None;
        for (index, (x, w, item)) in [
            (13., 38., Action::ZoomOut),
            (55., 74., Action::Reset),
            (133., 38., Action::ZoomIn),
            (178., 97., Action::Playback),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(x, 350., w, 32.);
            if button(60 + index, r, "", false).0 {
                action = Some(item);
            }
            match item {
                Action::Reset => text(r, &format!("{:.0}%", zoom * 100.), 14., INK),
                Action::Playback => {
                    icon(p, r.left_center() + vec2(17., 0.), item, paused);
                    let label = if paused { "Resume" } else { "Pause" };
                    text(r.with_min_x(r.left() + 25.), label, 14., INK);
                }
                _ => icon(p, r.center(), item, paused),
            }
        }
        if let Some(i) = switch {
            self.active = i;
            self.home();
            self.repaint = true;
        }
        action
    }
}

impl super::Controls {
    pub fn missing_thumbnail(&self) -> Option<&str> {
        if !self.is_open() {
            return None;
        }
        let group = self.catalog.groups.get(self.catalog.active)?;
        group.current_model?;
        group.entries[group.visible()]
            .iter()
            .map(|(_, cmd)| cmd[1].as_str())
            .find(|id| !self.catalog.thumbnails.contains_key(*id))
    }

    pub fn set_thumbnail(&mut self, id: String, image: Option<([usize; 2], &[u8])>) {
        let texture = image.map(|(size, rgba)| {
            self.context().load_texture(
                &id,
                egui::ColorImage::from_rgba_unmultiplied(size, rgba),
                egui::TextureOptions::LINEAR,
            )
        });
        self.catalog.thumbnails.insert(id, texture);
    }
}

fn portrait(p: &egui::Painter, rect: Rect, texture: &egui::TextureHandle, full: bool) {
    let size = texture.size_vec2();
    // Use the top of the trimmed portrait for the grid. Never stretch the art.
    let height = if full { size.y } else { size.y * 0.42 };
    let scale = (rect.height() / height).min(if full {
        rect.width() / size.x
    } else {
        f32::INFINITY
    });
    let width = (size.x * scale).min(rect.width());
    let dest = Rect::from_center_size(rect.center(), vec2(width, height * scale));
    let du = width / (size.x * scale) * 0.5;
    let uv = Rect::from_min_max(
        egui::pos2(0.5 - du, 0.),
        egui::pos2(0.5 + du, height / size.y),
    );
    p.image(texture.id(), dest, uv, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::super::Controls;
    use super::{Duration, HoverPreview, Instant};

    #[test]
    fn outfits_hold_through_gaps_and_skipped_items() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut preview = HoverPreview::default();
        preview.point_at(Some(1), true, start);
        assert_eq!(preview.visible(at(179)), None);
        assert_eq!(preview.visible(at(180)), Some(1));

        preview.point_at(None, true, at(200));
        preview.point_at(Some(2), true, at(290));
        preview.point_at(Some(3), true, at(340));
        preview.point_at(Some(3), true, at(400));
        assert_eq!(preview.visible(at(419)), Some(1));
        assert_eq!(preview.visible(at(420)), Some(3));

        preview.point_at(None, true, at(430));
        preview.point_at(Some(3), true, at(470));
        assert_eq!(preview.deadline, None);
        assert_eq!(preview.visible(at(600)), Some(3));
        preview.point_at(None, true, at(610));
        assert_eq!(preview.visible(at(729)), Some(3));
        assert_eq!(preview.visible(at(730)), None);
    }

    #[test]
    fn early_leave_cancels_and_other_categories_do_not_hold() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut preview = HoverPreview::default();
        preview.point_at(Some(1), true, start);
        preview.point_at(None, true, at(100));
        assert_eq!(preview.visible(at(200)), None);
        assert_eq!(preview.deadline, None);

        preview.point_at(Some(1), false, at(210));
        assert_eq!(preview.visible(at(390)), Some(1));
        preview.point_at(Some(2), false, at(400));
        assert_eq!(preview.visible(at(410)), None);
        assert_eq!(preview.visible(at(580)), Some(2));
        preview.point_at(None, false, at(590));
        assert_eq!(preview.visible(at(590)), None);
    }

    #[test]
    fn model_cards_request_only_the_visible_rows_and_never_play_clips() {
        let mut controls = Controls::default();
        let entries = (0..10)
            .map(|i| (format!("Model {i}"), format!("id/{i}")))
            .collect();
        controls.catalog.add_models(entries, 9);
        assert_eq!(controls.missing_thumbnail(), None);
        controls.menu(0., 0.);
        // The final, partially populated row should still include its predecessor.
        for i in 6..10 {
            let id = format!("id/{i}");
            assert_eq!(controls.missing_thumbnail(), Some(id.as_str()));
            controls.set_thumbnail(id, None);
        }
        assert_eq!(controls.missing_thumbnail(), None);
        controls.scroll(true);
        assert_eq!(controls.missing_thumbnail(), Some("id/3"));
        assert_eq!(controls.catalog.preview_id(), None);
        controls.close();
        assert_eq!(controls.missing_thumbnail(), None);
    }
}

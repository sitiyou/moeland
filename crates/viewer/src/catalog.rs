//! One panel with drill-down navigation so opening the library never widens the surface.
use super::menu::{BERRY, INK, button_hovered};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Ui, pos2, vec2};

#[derive(Default)]
pub struct Catalog {
    groups: Vec<Group>,
    group: Option<usize>,
    page: usize,
    pending: Option<Vec<String>>,
    pub repaint: bool,
}
struct Group {
    title: String,
    entries: Vec<(String, Vec<String>)>,
}
const PAGE: usize = 5;
impl Catalog {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
    pub fn add(&mut self, title: &str, entries: Vec<(String, Vec<String>)>) {
        if !entries.is_empty() {
            self.groups.push(Group {
                title: title.to_owned(),
                entries,
            });
        }
    }
    pub fn take(&mut self) -> Option<Vec<String>> {
        self.pending.take()
    }
    pub fn home(&mut self) {
        self.group = None;
        self.page = 0;
    }
    pub fn scroll(&mut self, up: bool) -> bool {
        let Some(i) = self.group else { return false };
        let count = if i == usize::MAX {
            self.groups.len()
        } else {
            self.groups[i].entries.len()
        };
        let pages = count.div_ceil(PAGE);
        self.page = if up {
            self.page.saturating_sub(1)
        } else {
            (self.page + 1).min(pages - 1)
        };
        true
    }
    pub(super) fn show(&mut self, ui: &Ui, min: Pos2) -> bool {
        if self.groups.is_empty() {
            return false;
        }
        let button = |id: usize, rect: Rect, text: &str, accent: bool| {
            let p = ui.painter();
            let r = ui.interact(
                rect,
                ui.id().with(("catalog", self.group, self.page, id)),
                Sense::click(),
            );
            if button_hovered(ui, rect) || accent {
                p.rect_filled(rect, 10, Color32::from_rgb(255, 228, 235));
            }
            let mut label = text.to_owned();
            let font = FontId::proportional(14.);
            while p.layout_no_wrap(label.clone(), font.clone(), INK).size().x > rect.width() - 8.
                && label.chars().count() > 2
            {
                label = label.trim_end_matches('…').to_owned();
                label.pop();
                label.push('…');
            }
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                font,
                if accent { BERRY } else { INK },
            );
            r.clicked()
        };
        let Some(i) = self.group else {
            if button(
                0,
                Rect::from_min_size(min + vec2(138., 12.), vec2(65., 28.)),
                "更多 ›",
                true,
            ) {
                self.group = Some(usize::MAX);
                self.repaint = true;
            }
            return false;
        };
        let root = i == usize::MAX;
        let title = if root {
            "模型与演出"
        } else {
            &self.groups[i].title
        };
        let back = button(
            0,
            Rect::from_min_size(min + vec2(9., 10.), vec2(55., 29.)),
            "‹ 返回",
            true,
        );
        ui.painter().text(
            min + vec2(133., 25.),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(16.),
            INK,
        );
        let n = if root {
            self.groups.len()
        } else {
            self.groups[i].entries.len()
        };
        let total = n.div_ceil(PAGE);
        let mut selection = None;
        for (row, idx) in (self.page * PAGE..n).take(PAGE).enumerate() {
            let label = if root {
                &self.groups[idx].title
            } else {
                &self.groups[i].entries[idx].0
            };
            let rect = Rect::from_min_size(min + vec2(9., 50. + row as f32 * 36.), vec2(194., 34.));
            if root {
                ui.painter().text(
                    rect.right_center() - vec2(16., 0.),
                    Align2::CENTER_CENTER,
                    "›",
                    FontId::proportional(17.),
                    BERRY,
                );
            }
            if button(row + 1, rect, label, label.starts_with("✓ ")) {
                selection = Some(idx);
            }
        }
        let nav = |x| Rect::from_min_size(min + vec2(x, 235.), vec2(56., 30.));
        let prev = total > 1 && button(6, nav(10.), "‹", true);
        let next = total > 1 && button(7, nav(146.), "›", true);
        ui.painter().text(
            pos2(min.x + 106., min.y + 250.),
            Align2::CENTER_CENTER,
            if total > 1 {
                format!("{} / {total}", self.page + 1)
            } else {
                format!("共 {n} 项")
            },
            FontId::proportional(13.),
            BERRY,
        );
        if back {
            self.group = if root { None } else { Some(usize::MAX) };
            self.page = 0;
        } else if let Some(idx) = selection {
            if root {
                self.group = Some(idx);
                self.page = 0;
            } else {
                self.pending = Some(self.groups[i].entries[idx].1.clone());
                self.home();
            }
        } else if next || prev {
            self.page = (self.page + if next { 1 } else { total - 1 }) % total;
        } else {
            return true;
        }
        self.repaint = true;
        true
    }
}

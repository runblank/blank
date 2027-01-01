//! The ones used recently, over the other templates.

use blank_protocol::whatsapp::TemplateLine;
use gpui::App;

use super::{
    TemplateChooser,
    keys::{is, named},
};

impl TemplateChooser {
    /// Whether nothing narrows the list, so that it begins with the ones used recently.
    pub(super) fn is_plain(&self, cx: &App) -> bool {
        self.find.read(cx).words(cx).is_empty() && self.filters.read(cx).is_empty()
    }

    /// The groups of rows on the page shown, from top to bottom. The page a person starts on
    /// has the ones used recently over the others.
    pub(super) fn groups(&self, cx: &App) -> Vec<(Option<&'static str>, Vec<&TemplateLine>)> {
        let first = self.is_plain(cx) && self.pages.read(cx).offset() == 0;
        if !first || self.recent.is_empty() {
            return vec![(None, self.rows.iter().collect())];
        }
        let others = self.rows.iter().filter(|line| {
            let mut recent = self.recent.iter();
            !recent.any(|recent| is(line, &named(recent)))
        });
        vec![
            (Some("Used recently"), self.recent.iter().collect()),
            (Some("All templates"), others.collect()),
        ]
    }

    /// The rows of all groups, in the order they are shown.
    pub(super) fn rows_shown(&self, cx: &App) -> Vec<&TemplateLine> {
        let groups = self.groups(cx).into_iter();
        groups.flat_map(|(_, rows)| rows).collect()
    }

    /// Scrolls as far as the row at `at` needs. The first row of a group takes the words over
    /// it along.
    pub(super) fn show_row(&self, at: usize, cx: &App) {
        let mut rows = 0;
        let mut lines = 0;
        for (words, group) in self.groups(cx) {
            let over = usize::from(words.is_some());
            if at < rows + group.len() {
                let line = lines + over + at - rows;
                let line = if at == rows { line - over } else { line };
                return self.scroll.scroll_to_item(line);
            }
            rows += group.len();
            lines += group.len() + over;
        }
    }
}

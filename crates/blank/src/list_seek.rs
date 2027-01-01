//! Showing one row that was asked for by its key, on whichever page of the list it stands.

use blank_core::{Json, ListPage};
use gpui::{Context, ScrollStrategy, Task};

use super::{ListNotice, ListView};

/// How many rows are looked through at once.
const LOOK_THROUGH: u32 = 500;

/// A row that is to be shown as soon as it is found.
pub(super) struct Sought {
    key: Json,
    /// The pages are being looked through for it.
    looking: Option<Task<()>>,
}

impl ListView {
    /// Marks the row with this key and scrolls to it, once the list that is being read shows.
    /// Nothing is marked when the list has no such row.
    pub fn seek_row(&mut self, key: Json) {
        self.sought = Some(Sought { key, looking: None });
    }

    /// Marks the row that is sought when the page shown has it, and looks for its page
    /// otherwise.
    pub(super) fn find_sought(&mut self, cx: &mut Context<Self>) {
        let (Some(sought), Some(page)) = (&mut self.sought, &self.page) else {
            return;
        };
        if let Some(row) = page.row_keys.iter().position(|key| *key == sought.key) {
            self.sought = None;
            self.picked_row = Some(row);
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
            return;
        }
        if sought.looking.is_some() {
            return;
        }
        let key = sought.key.clone();
        sought.looking = Some(cx.spawn(async move |this, cx| {
            let mut before = 0;
            let place = loop {
                let read = this.update(cx, |this, cx| this.rows_after(before, cx));
                let Ok(Some(read)) = read else {
                    break None;
                };
                let Ok(page) = read.await else {
                    break None;
                };
                let mut keys = page.row_keys.iter();
                if let Some(place) = keys.position(|other| *other == key) {
                    break Some(before as usize + place);
                }
                if page.row_keys.len() < LOOK_THROUGH as usize {
                    break None;
                }
                before += LOOK_THROUGH;
            };
            this.update(cx, |this, cx| this.go_to_sought(place, cx))
                .ok();
        }));
    }

    /// Reads the rows after the first `before` ones, as the list shows them now.
    fn rows_after(&self, before: u32, cx: &gpui::App) -> Option<Task<anyhow::Result<ListPage>>> {
        let store = self.store.as_ref()?.read(cx);
        let query = self.current_choices().query();
        let (list, scope) = (self.list_id.as_deref()?, self.scope.as_deref());
        store.list_find(list, scope, LOOK_THROUGH, before, query, cx)
    }

    /// Goes to the page with the row that was found at `place`, or stops looking.
    fn go_to_sought(&mut self, place: Option<usize>, cx: &mut Context<Self>) {
        let rows = self.page.as_ref().map(|page| page.look.per_page);
        let page = place
            .zip(rows)
            .map(|(place, rows)| place / rows.max(1) as usize + 1);
        match page {
            Some(page) if page != self.page_request().0 => self.go_to_page(page, cx),
            // It came in between, or there is none.
            Some(_) => cx.emit(ListNotice::PageChanged),
            None => self.sought = None,
        }
    }
}

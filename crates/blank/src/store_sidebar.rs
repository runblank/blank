//! What the sidebar needs of the workspace, and moving a list or page in it.

use blank_core::{ListSummary, PageSummary, Place, SidebarChange, move_in_sidebar};
use blank_protocol::{MoveInSidebar, call};
use gpui::{Context, Task};

use crate::store::Store;

/// Puts lists and pages where `changes` say, and returns what takes that back.
fn place(
    lists: &mut [ListSummary],
    pages: &mut [PageSummary],
    changes: Vec<SidebarChange>,
) -> Vec<SidebarChange> {
    let mut before = Vec::new();
    for mut change in changes {
        let stands = match &change.place {
            Place::List(id) => lists
                .iter_mut()
                .find(|list| &list.id == id)
                .map(|list| (&mut list.group, &mut list.order)),
            Place::Page(id) => pages
                .iter_mut()
                .find(|page| &page.id == id)
                .map(|page| (&mut page.group, &mut page.order)),
            _ => None,
        };
        if let Some((group, order)) = stands {
            std::mem::swap(group, &mut change.group);
            std::mem::swap(order, &mut change.order);
            before.push(change);
        }
    }
    before
}

impl Store {
    /// How many actions have a time and wait for it, or run.
    pub fn scheduled_count(&self) -> u64 {
        self.scheduled
    }

    /// Whether this person may move lists and pages in the sidebar.
    pub fn may_arrange(&self) -> bool {
        self.may_arrange
    }

    /// Moves a list or page in the sidebar. It stands there at once. When the server doesn't
    /// keep it, it goes back and the answer says why.
    pub fn move_in_sidebar(
        &mut self,
        asked: MoveInSidebar,
        cx: &mut Context<Self>,
    ) -> Option<Task<Option<String>>> {
        let (group, before) = (asked.group.as_deref(), asked.before.as_ref());
        let moved = move_in_sidebar(&self.lists, &self.pages, &asked.what, group, before)?;
        if moved.changes.is_empty() {
            return None;
        }
        let answer = self.open_link()?.call::<call::MoveInSidebar>(asked);
        let back = place(&mut self.lists, &mut self.pages, moved.changes);
        cx.notify();
        Some(cx.spawn(async move |this, cx| {
            let refused = match answer.await {
                Ok(arranged) if arranged.done => return None,
                Ok(arranged) => arranged.refusal.unwrap_or_else(|| {
                    "This could not be saved, and nothing was changed.".to_string()
                }),
                Err(_) => "Blank could not save this. Nothing was changed.".to_string(),
            };
            this.update(cx, |store, cx| {
                place(&mut store.lists, &mut store.pages, back);
                cx.notify();
            })
            .ok();
            Some(refused)
        }))
    }
}

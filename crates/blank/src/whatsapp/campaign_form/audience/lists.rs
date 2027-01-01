//! The lists with phone numbers, beside the people of one of them.

use blank_protocol::whatsapp::AudienceList;
use blank_theme::ActiveTheme;
use blank_ui::sizes::CORNER_CONTROL;
use gpui::{Context, Div, Entity, FontWeight, Stateful, div, prelude::*, px};

use super::{Audience, people::People};
use crate::whatsapp::parts::amount::count;

impl Audience {
    pub(super) fn nav(&self, people: &Entity<People>, cx: &Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let open = &people.read(cx).list.list;
        let lists = self.lists.iter().flatten();
        let lines: Vec<Stateful<Div>> = lists
            .map(|list| self.line(list, list.list == *open, people, cx))
            .collect();
        div()
            .id("audience-lists")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(172.0))
            .h_full()
            .p(px(10.0))
            .overflow_y_scroll()
            .border_r_1()
            .border_color(colors.line)
            .bg(colors.band)
            .children(lines)
    }

    /// One list and how many rows it has.
    fn line(
        &self,
        list: &AudienceList,
        open: bool,
        people: &Entity<People>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let rows = self.seen.iter().find(|seen| seen.id == list.list);
        let rows = rows.and_then(|seen| seen.count).unwrap_or(list.people);
        let (people, opens) = (people.clone(), list.clone());
        div()
            .id(("audience-list", self.place_of(list)))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(32.0))
            .px(px(10.0))
            .rounded(px(CORNER_CONTROL))
            .cursor_pointer()
            .font_weight(FontWeight::MEDIUM)
            .map(|this| match open {
                true => this.bg(colors.pick),
                false => this.hover(move |style| style.bg(colors.hover)),
            })
            .on_click(move |_, _, cx| {
                people.update(cx, |people, cx| people.open(opens.clone(), cx));
            })
            .child(div().flex_1().min_w_0().truncate().child(list.name.clone()))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(colors.soft)
                    .child(count(rows)),
            )
    }

    fn place_of(&self, list: &AudienceList) -> usize {
        let mut lists = self.lists.iter().flatten();
        lists.position(|one| one.list == list.list).unwrap_or(0)
    }
}

//! The upper part of a group's panel: what the group is called, and the link to join it.

use blank_protocol::whatsapp::Group;
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CORNER_CONTROL};
use gpui::{App, Context, Div, FontWeight, SharedString, div, prelude::*, px};

use super::{
    group_picture,
    info::{GroupInfo, PICTURE, Spot},
};
use crate::whatsapp::{Place, chats::Files};

/// A part of the panel under a line.
pub(super) fn section(cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .pt(px(12.0))
        .px(px(18.0))
        .pb(px(14.0))
        .border_t_1()
        .border_color(cx.theme().colors.line)
}

/// What a part is called, and quietly how many there are.
pub(super) fn heading(words: &'static str, many: Option<String>, cx: &App) -> Div {
    div()
        .flex()
        .mb(px(8.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words)
        .children(many.map(|many| {
            div()
                .ml(px(7.5))
                .font_weight(FontWeight::NORMAL)
                .text_color(cx.theme().colors.soft)
                .child(many)
        }))
}

/// Why something wasn't done, in small red letters.
pub(super) fn why(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .mt(px(3.0))
        .text_meta()
        .line_height(px(17.0))
        .text_color(cx.theme().colors.bad)
        .child(words.into())
}

impl GroupInfo {
    /// Why the last thing at this place wasn't done.
    pub(super) fn why_not(&self, spot: &Spot, cx: &App) -> Option<Div> {
        let (_, words) = self.refused.as_ref().filter(|(at, _)| at == spot)?;
        Some(why(words.clone(), cx))
    }

    /// The picture, the name, what the group is for, and the way to change them.
    pub(super) fn top(&self, group: &Group, open: bool, cx: &mut Context<Self>) -> Div {
        let photo = group.photo.as_ref();
        let photo = photo.and_then(|photo| Files::picture(&self.files, photo, cx));
        let about = (!group.about.is_empty()).then(|| group.about.clone());
        let edit = open.then(|| {
            let group = Some(self.id.clone());
            let place = Place::GroupForm { group };
            self.frame.opens("edit-group", "Edit", place).plain()
        });
        let refused = group.why.clone().filter(|_| open);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .pt(px(16.0))
            .px(px(18.0))
            .pb(px(14.0))
            .text_center()
            .child(group_picture(photo, PICTURE, 26.0, cx))
            .child(
                div()
                    .max_w_full()
                    .text_size(px(14.0))
                    .line_height(px(22.4))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(group.line.name.clone()),
            )
            .children(about.map(|about| {
                div()
                    .max_w_full()
                    .text_color(cx.theme().colors.soft)
                    .child(about)
            }))
            .children(refused.map(|words| why(words, cx).mt_0()))
            .children(edit)
    }

    /// The link to join, and what can be done with it. Meta makes it with the group.
    pub(super) fn link(&self, group: &Group, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let link = group.link.clone();
        let none = link.is_none();
        let shown = link.clone().unwrap_or_default();
        let shown = shown.trim_start_matches("https://").to_string();
        let icon = match self.copied {
            Some(_) => icons::CHECK,
            None => icons::COPY,
        };
        let copy = Button::new("copy-link", "Copy the link")
            .quiet()
            .icon_only(icon)
            .low(24.0)
            .disabled(none)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.copy(link.as_deref().unwrap_or_default(), cx);
            }));
        let field = div()
            .flex()
            .items_center()
            .h(px(30.0))
            .pl(px(10.0))
            .pr(px(3.0))
            .border_1()
            .border_color(colors.edge)
            .rounded(px(CORNER_CONTROL))
            .bg(colors.field)
            .child(div().flex_1().min_w_0().truncate().child(shown))
            .child(copy);
        let place = Place::SendGroupLink {
            group: self.id.clone(),
        };
        let send = self.frame.opens("send-link", "Send the link", place);
        let new = Button::new("new-link", "New link")
            .plain()
            .full()
            .disabled(none || self.doing.is_some())
            .on_click(cx.listener(|this, _, window, cx| {
                let words = "The old link stops working for everyone who has it.";
                this.ask(Spot::NewLink, words, "Make a new link", window, cx);
            }));
        let buttons = div()
            .flex()
            .gap(px(8.0))
            .mt(px(8.0))
            .child(div().flex_1().child(send.plain().full().disabled(none)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .child(new)
                    .children(self.question(&Spot::NewLink)),
            );
        let joining = match group.approved {
            true => "You approve each person.",
            false => "Anyone with the link can join.",
        };
        section(cx)
            .child(heading("Link to join", None, cx))
            .child(field)
            .child(buttons)
            .children(self.why_not(&Spot::NewLink, cx))
            .child(div().mt(px(8.0)).text_color(colors.soft).child(joining))
    }
}

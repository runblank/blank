//! The upper part of a group's panel: what the group is called.

use blank_protocol::whatsapp::Group;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{App, Context, Div, FontWeight, SharedString, div, prelude::*, px};

use super::{
    group_picture,
    info::{GroupInfo, PICTURE},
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
}

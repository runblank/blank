//! The lower part of a group's panel: who is in the group.

use blank_protocol::whatsapp::{Group, Member};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::rules::groups::MOST_PEOPLE;
use gpui::{App, Context, Div, FontWeight, div, prelude::*, px};

use super::{
    info::GroupInfo,
    info_top::{heading, section},
};
use crate::whatsapp::parts::{amount::count, written_phone};

/// What somebody is called, and their phone number under it.
fn person(member: &Member, cx: &App) -> Div {
    let phone = member.phone.as_deref().map(written_phone);
    let (name, phone) = match member.person.is_empty() {
        true => (phone.unwrap_or_default(), None),
        false => (member.person.clone(), phone),
    };
    div()
        .flex_1()
        .min_w_0()
        .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
        .children(phone.map(|phone| {
            div()
                .text_meta()
                .text_color(cx.theme().colors.soft)
                .child(phone)
        }))
}

impl GroupInfo {
    /// Who is in the group.
    pub(super) fn people(&self, group: &Group, cx: &mut Context<Self>) -> Div {
        let many = format!("{} of {MOST_PEOPLE}", count(group.members.len() as u64));
        let rows = group.members.iter().map(|member| {
            div()
                .flex()
                .flex_none()
                .py(px(5.0))
                .child(person(member, cx))
        });
        let rows: Vec<Div> = rows.collect();
        let nobody = rows.is_empty().then(|| {
            div()
                .text_color(cx.theme().colors.soft)
                .child("Nobody has joined yet.")
        });
        section(cx)
            .child(heading("People", Some(many), cx))
            .children(rows)
            .children(nobody)
    }
}

//! The lower part of a group's panel: who wants to join, who is in the group, and its end.

use blank_protocol::whatsapp::{Group, Member};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::{
    ChangeMembers, MemberAction, refusals::groups::full, rules::groups::MOST_PEOPLE,
};
use gpui::{App, Context, Div, FontWeight, SharedString, div, prelude::*, px};

use super::{
    info::{GroupInfo, Spot},
    info_top::{heading, section, why},
};
use crate::whatsapp::parts::{Notice, When, amount::count, written_phone};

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
    fn change(&mut self, member: &str, action: MemberAction, cx: &mut Context<Self>) {
        let change = ChangeMembers {
            group: self.id.clone(),
            people: vec![member.to_string()],
            action,
        };
        let spot = Spot::Member(member.to_string());
        self.run::<ChangeMembers>(spot, &change, |_, _| {}, cx);
    }

    /// Who wants to join, the longest waiting first. Missing while nobody does.
    pub(super) fn requests(&self, group: &Group, cx: &mut Context<Self>) -> Option<Div> {
        if group.asked.is_empty() {
            return None;
        }
        let is_full = group.members.len() >= MOST_PEOPLE;
        let notice = is_full.then(|| {
            let notice = Notice::new(full().why).narrow();
            div().mb(px(8.0)).child(notice)
        });
        let asked = count(u64::from(group.line.asked));
        let rows = group.asked.iter().enumerate();
        let rows = rows.map(|(index, member)| {
            let row = self.request(member, is_full, cx);
            row.when(index > 0, |this| {
                this.border_t_1().border_color(cx.theme().colors.line)
            })
        });
        let rows: Vec<Div> = rows.collect();
        let section = section(cx).child(heading("Want to join", Some(asked), cx));
        Some(section.children(notice).children(rows))
    }

    /// Somebody who wants to join, and letting them in.
    fn request(&self, member: &Member, is_full: bool, cx: &mut Context<Self>) -> Div {
        let id = member.id.clone();
        let busy = member.waits || self.doing.is_some();
        let refused = self.why_not(&Spot::Member(id.clone()), cx);
        let refused = refused.or_else(|| member.why.clone().map(|words| why(words, cx)));
        let button = |action: MemberAction, words: &'static str, cx: &mut Context<Self>| {
            let id = id.clone();
            Button::new(SharedString::from(format!("{words}-{id}")), words)
                .low(26.0)
                .on_click(cx.listener(move |this, _, _, cx| this.change(&id, action, cx)))
        };
        let approve = button(MemberAction::Approve, "Approve", cx)
            .plain()
            .disabled(is_full || member.why.is_some() || busy);
        let reject = button(MemberAction::Reject, "Reject", cx).quiet();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(8.0))
            .pb(px(10.0))
            .child(person(member, cx).flex_none())
            .child(
                div()
                    .text_meta()
                    .text_color(cx.theme().colors.soft)
                    .child(When::at(member.at).full_date_and_time()),
            )
            .children(refused)
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .mt(px(7.0))
                    .child(approve)
                    .child(reject.disabled(busy)),
            )
    }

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

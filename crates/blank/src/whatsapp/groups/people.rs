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

    /// Takes somebody out of the group, once that was asked.
    pub(super) fn remove(&mut self, member: &str, cx: &mut Context<Self>) {
        self.change(member, MemberAction::Remove, cx);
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

    /// Who is in the group. `open` says whether anybody can still be taken out.
    pub(super) fn people(&self, group: &Group, open: bool, cx: &mut Context<Self>) -> Div {
        let many = format!("{} of {MOST_PEOPLE}", count(group.members.len() as u64));
        let rows = group.members.iter().map(|member| {
            let spot = Spot::Member(member.id.clone());
            let refused = self.why_not(&spot, cx);
            let refused = refused.or_else(|| member.why.clone().map(|words| why(words, cx)));
            let busy = member.waits || self.doing.is_some();
            let remove = open.then(|| self.remove_button(member, busy, cx));
            let row = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(person(member, cx))
                .children(remove);
            div()
                .flex_none()
                .py(px(5.0))
                .child(row)
                .children(refused.filter(|_| open))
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

    fn remove_button(&self, member: &Member, busy: bool, cx: &mut Context<Self>) -> Div {
        let spot = Spot::Member(member.id.clone());
        let name = match member.person.is_empty() {
            true => member.phone.as_deref().map(written_phone),
            false => Some(member.person.clone()),
        };
        let words = format!(
            "{} can't use the link to join again.",
            name.unwrap_or_default()
        );
        let question = self.question(&spot);
        let button = Button::new(
            SharedString::from(format!("remove-{}", member.id)),
            "Remove",
        )
        .quiet()
        .soft()
        .low(24.0)
        .disabled(busy)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.ask(spot.clone(), words.clone(), "Remove", window, cx);
        }));
        div()
            .relative()
            .flex_none()
            .mr(px(-9.0))
            .child(button)
            .children(question)
    }

    /// The end of the group.
    pub(super) fn end(&self, group: &Group, cx: &mut Context<Self>) -> Div {
        let people = count(group.members.len() as u64);
        let words = format!(
            "This removes all {people} people and closes the group. The messages stay in Blank."
        );
        let delete = Button::new("delete-group", "Delete group")
            .danger()
            .full()
            .disabled(self.doing.is_some())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask(Spot::Delete, words.clone(), "Delete group", window, cx);
            }));
        let delete = div().relative().child(delete);
        section(cx)
            .child(delete.children(self.question(&Spot::Delete)))
            .children(self.why_not(&Spot::Delete, cx))
    }
}

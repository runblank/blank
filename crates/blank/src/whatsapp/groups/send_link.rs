//! Sending the link of a group to people.

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, LinkPerson, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::rules::groups::MOST_PEOPLE;
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, IntoElement, Render,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::link_people::{LinkPeople, PickedOthers};
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{Dialog, amount::count, ask},
};

/// The window that chooses who gets the link.
pub struct SendGroupLink {
    /// The group's id.
    id: String,
    frame: Frame,
    focus: FocusHandle,
    group: Option<Group>,
    /// It needs a window, so it is made when it is first drawn.
    people: Option<(Entity<LinkPeople>, Subscription)>,
    reading: Option<Task<()>>,
}

impl SendGroupLink {
    pub fn new(group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            id: group,
            frame,
            focus: cx.focus_handle(),
            group: None,
            people: None,
            reading: None,
        };
        this.read(cx);
        this
    }

    /// Reads the group. One that is gone closes the window.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, id) = (self.frame.clone(), self.id.clone());
        let came = |this: &mut Self, group: Option<Group>, cx: &mut Context<Self>| {
            let Some(group) = group else {
                return this.frame.close_dialog(cx);
            };
            this.group = Some(group);
            this.tell_people(cx);
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppGroup, _>(&frame, GroupOf { id }, cx, came);
    }

    /// Says to the list who can be picked.
    fn tell_people(&self, cx: &mut Context<Self>) {
        if let (Some((people, _)), Some(group)) = (&self.people, &self.group) {
            let number = group.link_in_review.then(|| group.line.number.clone());
            people.update(cx, |people, cx| people.set_in_review(number, cx));
        }
    }

    fn picked<'a>(&self, cx: &'a App) -> &'a [LinkPerson] {
        let people = self.people.as_ref();
        people.map_or(&[], |(people, _)| people.read(cx).picked())
    }

    /// How many are picked, or how many could still join.
    fn stands(&self, group: &Group, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let line = div().flex_1().min_w_0();
        let many = self.picked(cx).len();
        let places = MOST_PEOPLE.saturating_sub(group.members.len());
        let one = places == 1;
        let line = line.text_color(colors.soft);
        if many == 0 {
            let words = if one { "place" } else { "places" };
            return line.child(format!("{places} {words} left"));
        }
        let many_picked = format!("{} picked.", count(many as u64));
        if many > places {
            let are = if one { "place is" } else { "places are" };
            let over = format!("Only {places} {are} left, so not everyone can join.");
            return line.flex().gap(px(4.0)).child(many_picked).child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.note_ink)
                    .child(over),
            );
        }
        line.child(many_picked)
    }
}

impl PlaceView for SendGroupLink {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let people = self.people.as_ref();
        Some(people.map_or_else(|| self.focus.clone(), |(people, _)| people.focus_handle(cx)))
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Groups) {
            self.read(cx);
            if let Some((people, _)) = &self.people {
                people.update(cx, LinkPeople::read);
            }
        }
    }
}

impl Render for SendGroupLink {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.people.is_none() {
            let (id, frame) = (self.id.clone(), self.frame.clone());
            let people = cx.new(|cx| LinkPeople::new(id, frame, window, cx));
            window.focus(&people.focus_handle(cx), cx);
            let heard = cx.subscribe(&people, |_, _, _: &PickedOthers, cx| cx.notify());
            self.people = Some((people, heard));
            self.tell_people(cx);
        }
        let people = self.people.as_ref().map(|(people, _)| people.clone());
        let (find, many) = people.as_ref().map_or((None, None), |people| {
            let people = people.read(cx);
            (Some(people.find.clone()), people.many(cx))
        });
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(42.0))
            .px(px(20.0))
            .pb(px(8.0))
            .children(find)
            .children(many);
        let group = self.group.as_ref();
        let title = group.map_or(String::new(), |group| {
            format!("Send the link to {}", group.line.name)
        });
        let (frame, close) = (self.frame.clone(), self.frame.clone());
        Dialog::new(title, &self.focus, move |_, cx| frame.close_dialog(cx))
            .bar(bar)
            .child(div().flex().flex_1().min_h_0().children(people))
            .footer(group.map_or_else(|| div().flex_1(), |group| self.stands(group, cx)))
            .footer(
                Button::new("link-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| close.close_dialog(cx)),
            )
    }
}

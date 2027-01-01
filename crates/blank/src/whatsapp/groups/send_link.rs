//! Sending the link of a group to people.

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, LinkPerson, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{Content, FileRef, group_link_text, rules::groups::MOST_PEOPLE};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, IntoElement, Render,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    group_fields::invite_phone,
    link_people::{LinkPeople, PickedOthers},
};
use crate::whatsapp::{
    Frame, PlaceView,
    chats::Files,
    links::one::read_shown_name,
    parts::{Dialog, amount::count, ask},
};

/// How wide the picture of the group is on the phone.
const PICTURE: f32 = 36.0;

/// The window that chooses who gets the link.
pub struct SendGroupLink {
    /// The group's id.
    id: String,
    frame: Frame,
    focus: FocusHandle,
    group: Option<Group>,
    /// The name customers see above the chat.
    business: String,
    /// It needs a window, so it is made when it is first drawn.
    people: Option<(Entity<LinkPeople>, Subscription)>,
    /// Where the photo of the group comes from.
    files: Entity<Files>,
    reading: Option<Task<()>>,
    reading_name: Option<Task<()>>,
    _heard: Subscription,
}

impl SendGroupLink {
    pub fn new(group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()).filling(PICTURE, PICTURE));
        let heard = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            id: group,
            frame,
            focus: cx.focus_handle(),
            group: None,
            business: String::new(),
            people: None,
            files,
            reading: None,
            reading_name: None,
            _heard: heard,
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
            if this.reading_name.is_none() {
                let number = Some(group.line.number.clone());
                let named = |this: &mut Self, name: String, cx: &mut Context<Self>| {
                    this.business = name;
                    cx.notify();
                };
                this.reading_name = read_shown_name(&this.frame, number, cx, named);
            }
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

    /// The link on the phone of somebody who gets it.
    fn phone(&self, group: &Group, cx: &App) -> Div {
        let (people, colors) = (self.people.as_ref(), cx.theme().colors);
        let person = people.and_then(|(people, _)| people.read(cx).on_phone());
        let photo = group.photo.as_ref();
        let photo = photo.and_then(|photo| Files::picture(&self.files, photo, cx));
        let phone = person.map(|person| {
            let link = group.link.clone().unwrap_or_default();
            let invite = Content::GroupLink {
                text: group_link_text(None, &person.person, &link),
                group: group.line.name.clone(),
                link,
                photo: photo.as_ref().map(|_| FileRef::default()),
                approved: group.approved,
                id: String::new(),
            };
            invite_phone(&self.business, invite, photo)
        });
        div()
            .flex_none()
            .w(px(292.0))
            .py(px(12.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .overflow_hidden()
            .children(phone)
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
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .children(people)
                    .children(group.map(|group| self.phone(group, cx))),
            )
            .footer(group.map_or_else(|| div().flex_1(), |group| self.stands(group, cx)))
            .footer(
                Button::new("link-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| close.close_dialog(cx)),
            )
    }
}

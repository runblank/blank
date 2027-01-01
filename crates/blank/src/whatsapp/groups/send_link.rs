//! Sending the link of a group to people.

use blank_protocol::{
    call,
    whatsapp::{DoneOr, Group, GroupOf, LinkPerson, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::{
    Content, FileRef, Money, Refusal, SendGroupLink as Send, group_link_text,
    rules::groups::MOST_PEOPLE,
};
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, FontWeight, IntoElement, Render,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use super::{
    group_fields::invite_phone,
    link_people::{LinkPeople, PickedOthers},
};
use crate::whatsapp::{
    Frame, PlaceView,
    chats::Files,
    links::one::read_shown_name,
    parts::{
        Dialog,
        amount::{charged, count},
        ask, written_phone,
    },
    write::send::run,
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
    /// What it costs to send the link to those who are picked, once it is known.
    price: Option<Money>,
    pricing: Option<Task<()>>,
    sending: Option<Task<()>>,
    /// Why it didn't go out the last time.
    refused: Option<SharedString>,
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
            price: None,
            pricing: None,
            sending: None,
            refused: None,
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

    /// What sends the link to everybody who is picked.
    fn filled(&self, cx: &App) -> Send {
        let picked = self.picked(cx).iter();
        Send {
            group: self.id.clone(),
            to: picked.map(|person| person.phone.clone()).collect(),
            new_link: false,
        }
    }

    /// Asks what the link costs, which is nothing for those who wrote lately.
    fn ask_price(&mut self, cx: &mut Context<Self>) {
        (self.price, self.pricing, self.refused) = (None, None, None);
        cx.notify();
        if self.picked(cx).iter().all(|one| one.wrote_at.is_some()) {
            return;
        }
        let with = self.filled(cx);
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) = store.and_then(|store| store.whatsapp_check::<Send>(&with, cx)) else {
            return;
        };
        self.pricing = Some(cx.spawn(async move |this, cx| {
            let price = asked.await.ok().and_then(|would| cost(&would));
            this.update(cx, |this, cx| {
                this.price = price;
                cx.notify();
            })
            .ok();
        }));
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let with = self.filled(cx);
        let Some(store) = self.frame.store().filter(|_| self.sending.is_none()) else {
            return;
        };
        let run = run::<Send>(store, &with, cx);
        let people = self.picked(cx).to_vec();
        self.refused = None;
        self.sending = Some(cx.spawn(async move |this, cx| {
            let refused = run.await;
            this.update(cx, |this, cx| {
                this.sending = None;
                match refused.into_iter().next() {
                    Some(refused) => this.refused = Some(why_of(refused, &people)),
                    None => this.frame.close_dialog(cx),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// How many are picked and what it costs, or how many could still join.
    fn stands(&self, group: &Group, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let line = div().flex_1().min_w_0();
        if let Some(refused) = &self.refused {
            return line.text_color(colors.bad).child(refused.clone());
        }
        let (picked, number) = (self.picked(cx), &group.line.number);
        let places = MOST_PEOPLE.saturating_sub(group.members.len());
        let (many, one) = (picked.len(), places == 1);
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
        let cost = match &self.price {
            _ if picked.iter().all(|one| one.wrote_at.is_some()) => {
                format!(" Free, because they all wrote to {number} in the last 24 hours.")
            }
            Some(Money { amount, currency }) => {
                let about = if *amount == 0 { "" } else { "about " };
                format!(" Meta charges {about}{}.", charged(*amount, currency))
            }
            None => String::new(),
        };
        line.child(format!("{many_picked}{cost}"))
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

/// Why the link didn't go to `people`, with the name of the one it is about when it is for
/// several.
fn why_of(refused: Refusal, people: &[LinkPerson]) -> SharedString {
    let place = refused.at.as_deref().and_then(|at| at.strip_prefix("to."));
    let place = place.and_then(|place| place.parse::<usize>().ok());
    let about = place.and_then(|place| people.get(place));
    match about.filter(|_| people.len() > 1) {
        Some(about) => format!("{}: {}", written_phone(&about.person), refused.why).into(),
        None => refused.why.into(),
    }
}

/// What sending the link would cost. Missing while nobody knows Meta's price.
fn cost(would: &DoneOr) -> Option<Money> {
    let cost = would.would.as_ref()?.get("cost")?;
    Some(Money {
        amount: cost.get("amount")?.as_i64()?,
        currency: cost.get("currency")?.as_str()?.to_string(),
    })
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

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.sending.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for SendGroupLink {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.people.is_none() {
            let (id, frame) = (self.id.clone(), self.frame.clone());
            let people = cx.new(|cx| LinkPeople::new(id, frame, window, cx));
            window.focus(&people.focus_handle(cx), cx);
            let heard = cx.subscribe(&people, |this, _, _: &PickedOthers, cx| this.ask_price(cx));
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
            .footer(
                Button::new("link-send", "Send")
                    .disabled(self.picked(cx).is_empty())
                    .working(self.sending.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.send(cx))),
            )
    }
}

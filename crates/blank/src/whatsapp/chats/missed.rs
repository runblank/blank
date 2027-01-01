//! The people a campaign did not reach, in place of all chats.

use std::collections::HashMap;

use blank_core::ListQuery;
use blank_protocol::{
    call,
    whatsapp::{CampaignPeople, CampaignPeopleOf, CampaignPerson, ListOf, WhatsAppNews, WhyNot},
};
use gpui::{
    AnyElement, Context, Entity, IntoElement, Render, SharedString, Subscription, Task, Window,
    div, prelude::*,
};

use super::{
    ChatLine, ChatList, LastLine, ListEvent, Missed, PART, new_chat_button,
    open_chat::{OpenChat, OpenChatEvent, Who},
    shown,
};
use crate::{
    cloud_file::now_secs,
    whatsapp::{CampaignStart, Frame, Place, PlaceView, parts::amount::count},
};

/// The people one campaign did not reach for one reason, each with their chat.
pub struct MissedView {
    campaign: String,
    /// Why it did not reach them, by the name the server has for it.
    why: String,
    frame: Frame,
    parts: Option<Parts>,
    /// The parts of the list that are being read, by their first row.
    reading: HashMap<usize, Task<()>>,
    /// The message of the campaign in the chats that were read, by the chat.
    messages: HashMap<SharedString, String>,
}

/// The two halves of the view. They need a window, so they are made when it is first drawn.
struct Parts {
    list: Entity<ChatList>,
    open: Entity<OpenChat>,
    _heard: [Subscription; 2],
}

impl MissedView {
    pub fn new(campaign: String, why: String, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            campaign,
            why,
            frame,
            parts: None,
            reading: HashMap::new(),
            messages: HashMap::new(),
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Parts {
        let list = cx.new(|cx| ChatList::of_missed(window, cx));
        let open = cx.new(|cx| OpenChat::new(self.frame.clone(), true, window, cx));
        let heard = [
            cx.subscribe(&list, Self::listed),
            cx.subscribe(&open, |this, _, event, cx| {
                if let OpenChatEvent::WriteTo(somebody) = event {
                    this.frame.open(Place::ChatWith(somebody.clone()), cx);
                }
            }),
        ];
        Parts {
            list,
            open,
            _heard: heard,
        }
    }

    fn listed(&mut self, _: Entity<ChatList>, event: &ListEvent, cx: &mut Context<Self>) {
        let campaign = self.campaign.clone();
        match event {
            ListEvent::Open(chat) => self.show(chat.clone(), cx),
            ListEvent::Changed => self.reading.clear(),
            ListEvent::Read(from) => self.read(*from, cx),
            ListEvent::Back => self.frame.open(Place::Campaign { campaign }, cx),
            ListEvent::SendAgain => {
                let why = self.why.clone();
                let start = CampaignStart::Again { campaign, why };
                self.frame.open(Place::CampaignForm { start }, cx);
            }
        }
    }

    /// Opens the chat with one of them at the message of the campaign.
    fn show(&mut self, chat: SharedString, cx: &mut Context<Self>) {
        if let Some(parts) = &self.parts {
            let who = Who::Chat(chat.to_string());
            let message = self.messages.get(&chat).cloned();
            parts
                .open
                .update(cx, |open, cx| open.open_at(who, message, cx));
            let list = &parts.list;
            list.update(cx, |list, cx| list.set_open(Some(chat), cx));
        }
    }

    /// Reads the part of the list from the row `from` on.
    fn read(&mut self, from: usize, cx: &mut Context<Self>) {
        let Some(parts) = &self.parts else {
            return;
        };
        let list = parts.list.clone();
        let words = list.read(cx).wanted().words.clone();
        let find = ListQuery {
            search: (!words.is_empty()).then_some(words),
            ..ListQuery::default()
        };
        let asked = CampaignPeopleOf {
            campaign: self.campaign.clone(),
            why: reason(&self.why),
            list: ListOf {
                find,
                from: from as u64,
                count: PART as u64,
            },
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppCampaignPeople>(asked, cx))
        else {
            list.update(cx, |list, _| list.read_failed(from));
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let found = asked.await;
            this.update(cx, |this, cx| {
                this.reading.remove(&from);
                match found {
                    Ok(found) => this.take(&list, from, found, cx),
                    Err(_) => list.update(cx, |list, _| list.read_failed(from)),
                }
            })
            .ok();
        });
        self.reading.insert(from, task);
    }

    fn take(
        &mut self,
        list: &Entity<ChatList>,
        from: usize,
        found: CampaignPeople,
        cx: &mut Context<Self>,
    ) {
        let now = now_secs() as i64;
        let too_early = found.again_at.filter(|at| *at > now);
        let missed = Missed {
            campaign: self.campaign.clone().into(),
            why: why(reason(&self.why), found.people.total),
            again: found.can_get_again,
            later: too_early.map(shown::try_again),
        };
        // The numbers at the top are those of all of them, and not of those searched for.
        let all = list.read(cx).wanted().words.is_empty();
        let (rows, total) = (found.people.rows, found.people.total);
        let messages = rows.iter().filter_map(|row| {
            let message = row.message.clone()?;
            Some((SharedString::from(&row.chat), message))
        });
        self.messages.extend(messages);
        let rows: Vec<_> = rows.into_iter().map(line).collect();
        let first = rows.first().map(|row| row.id.clone());
        list.update(cx, |list, cx| {
            if all {
                list.set_missed(missed, cx);
            }
            list.set_rows(from, rows, total, cx);
        });
        let parts = self.parts.as_ref();
        if let Some(first) = first
            && parts.is_some_and(|parts| parts.open.read(cx).who().is_none())
        {
            self.show(first, cx);
        }
    }
}

/// One of them for the list, with their phone number where the last words are otherwise.
fn line(found: CampaignPerson) -> ChatLine {
    let phone = shown::reached(found.phone.as_deref(), None);
    ChatLine {
        id: found.chat.into(),
        name: found.person.into(),
        number: if found.sent_again { "Sent again" } else { "" }.into(),
        at: None,
        last: LastLine::Theirs(phone),
        waiting: false,
        group: false,
    }
}

/// The reason with the name a place has for it.
pub fn reason(name: &str) -> WhyNot {
    match name {
        "not_on_whats_app" => WhyNot::NotOnWhatsApp,
        "held_back" => WhyNot::HeldBack,
        "offers_stopped" => WhyNot::OffersStopped,
        "price" => WhyNot::Price,
        _ => WhyNot::Other,
    }
}

/// How many people were not reached, and why.
fn why(why: WhyNot, people: u64) -> SharedString {
    let why = match why {
        WhyNot::NotOnWhatsApp => "may not be on WhatsApp",
        WhyNot::HeldBack => "held back by Meta",
        WhyNot::OffersStopped => "stopped your offers",
        WhyNot::Price => "not reached at your price",
        WhyNot::OfferEnded => "after the offer ended",
        WhyNot::Other => return "Not delivered".into(),
    };
    format!("{} {why}", count(people)).into()
}

impl PlaceView for MissedView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![new_chat_button(&self.frame)]
    }

    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        let Place::Missed { campaign, why } = place else {
            return;
        };
        if (&self.campaign, &self.why) != (campaign, why) {
            (self.campaign, self.why) = (campaign.clone(), why.clone());
            self.reading.clear();
            self.messages.clear();
            self.parts = None;
            cx.notify();
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if let Some(parts) = &self.parts {
            parts.list.update(cx, |list, cx| list.read_again(cx));
            parts.open.update(cx, |open, cx| open.heard(news, cx));
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let parts = self.parts.as_ref();
        parts.is_some_and(|parts| parts.open.update(cx, |open, cx| open.dismiss(cx)))
    }
}

impl Render for MissedView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.parts.is_none() {
            let parts = self.make(window, cx);
            let list = parts.list.clone();
            self.parts = Some(parts);
            list.update(cx, |list, cx| list.read_again(cx));
        }
        let parts = self.parts.as_ref();
        div()
            .flex()
            .size_full()
            .min_h_0()
            .children(parts.map(|parts| parts.list.clone()))
            .children(parts.map(|parts| parts.open.clone()))
    }
}

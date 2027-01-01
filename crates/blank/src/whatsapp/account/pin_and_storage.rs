//! A number's PIN, and where Meta keeps its messages.

use blank_protocol::{
    call,
    whatsapp::{ByName, KeptIn, NumberFound, Part, WhatsAppNews},
};
use blank_ui::{Button, PickChoice, PickList, PickListEvent};
use blank_whatsapp::{
    META_DECIDES, ONE_HOUR, Refusal, STORAGE_COUNTRIES, SetStorage, country_of_phone,
    storage_country,
};
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::{ROOM, named_words, new_pin::NewPinWindow};
use crate::whatsapp::{
    Frame, PlaceView,
    frame::first_why,
    parts::{Notice, NoticeSign, When, ask},
    settings::setting_row,
    write::send::run,
};

/// How wide the choice of a place is.
const CHOICE_WIDTH: f32 = 186.0;

/// The PIN and storage of one number.
pub struct PinAndStorage {
    frame: Frame,
    number: String,
    /// How the number stands, once the server has said.
    found: Option<NumberFound>,
    pin: Option<Entity<NewPinWindow>>,
    /// The choice of where messages are kept, made when the window first draws it.
    places: Option<(Entity<PickList>, Subscription)>,
    /// Why Meta didn't change it.
    refused: Vec<Refusal>,
    changing: Option<Task<()>>,
    reading: Option<Task<()>>,
}

impl PinAndStorage {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            frame,
            number,
            found: None,
            pin: None,
            places: None,
            refused: Vec::new(),
            changing: None,
            reading: None,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let name = self.number.clone();
        let take = |this: &mut Self, found: Option<NumberFound>, cx: &mut Context<Self>| {
            // What somebody has chosen but not changed yet stays chosen.
            let chosen = this.wanted(cx);
            this.found = found;
            if chosen.is_none() {
                this.show_place(cx);
            }
            cx.notify();
        };
        let asked = ask::<call::WhatsAppNumber, _>(&self.frame, ByName { name }, cx, take);
        self.reading = asked;
    }

    /// Where messages are kept now, by the name of its choice.
    fn kept_in(&self) -> Option<&str> {
        Some(match &self.found.as_ref()?.kept_in {
            KeptIn::MetaDecides => META_DECIDES,
            KeptIn::OneHour => ONE_HOUR,
            KeptIn::Country(code) => storage_country(code),
        })
    }

    /// The place somebody has chosen, when it is another one than now.
    fn wanted(&self, cx: &App) -> Option<String> {
        let (places, _) = self.places.as_ref()?;
        let chosen = places.read(cx).chosen()?;
        (self.kept_in() != Some(chosen)).then(|| chosen.to_string())
    }

    /// Marks the place where messages are kept now.
    fn show_place(&self, cx: &mut Context<Self>) {
        let kept = self.kept_in().map(|kept| kept.to_string().into());
        if let Some((places, _)) = &self.places {
            places.update(cx, |places, cx| places.set_chosen(kept, cx));
        }
    }

    /// Every place Meta offers. The number's own country comes first among the countries.
    fn choices(&self) -> Vec<PickChoice> {
        let phone = self.found.as_ref().map(|found| &found.number.phone);
        let own = phone.and_then(|phone| country_of_phone(phone));
        let (own, others): (Vec<&str>, Vec<&str>) =
            (STORAGE_COUNTRIES.iter()).partition(|code| Some(**code) == own);
        let own = own.into_iter().map(storage_country);
        let others = others.into_iter().map(storage_country);
        let names = [META_DECIDES].into_iter().chain(own);
        let names = names.chain([ONE_HOUR]).chain(others);
        names
            .map(|name| PickChoice::new(name.to_string(), name.to_string()))
            .collect()
    }

    fn make_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = self.choices();
        let places = cx.new(|cx| {
            PickList::new(window, cx)
                .with_no_none()
                .with_choices(choices)
        });
        let picked = cx.subscribe(&places, |this, _, _: &PickListEvent, cx| {
            this.refused.clear();
            cx.notify();
        });
        self.places = Some((places, picked));
        self.show_place(cx);
    }

    /// Has Meta keep messages at the place that is chosen. The number stops until that is done.
    fn change(&mut self, cx: &mut Context<Self>) {
        let Some(keep_in) = self.wanted(cx).filter(|_| self.changing.is_none()) else {
            return;
        };
        let with = SetStorage {
            number: self.number.clone(),
            keep_in,
        };
        let Some(changed) = self
            .frame
            .store()
            .map(|store| run::<SetStorage>(store, &with, cx))
        else {
            return;
        };
        self.refused.clear();
        self.hold_places(true, cx);
        self.changing = Some(cx.spawn(async move |this, cx| {
            let refused = changed.await;
            this.update(cx, |this, cx| {
                this.changing = None;
                this.refused = refused;
                this.hold_places(false, cx);
                this.read(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn hold_places(&self, held: bool, cx: &mut Context<Self>) {
        if let Some((places, _)) = &self.places {
            places.update(cx, |places, cx| places.set_disabled(held, cx));
        }
    }
}

impl PinAndStorage {
    /// Since when the PIN stands, and the button that changes it.
    fn pin(&self, found: &NumberFound, cx: &App) -> Div {
        let words = match found.pin_set_at {
            Some(at) => format!("Set on {}", When::at(at).full_date()),
            None => "Meta no longer asks for a PIN for this number.".to_string(),
        };
        let change = self.pin.clone().filter(|_| found.pin_set_at.is_some());
        setting_row(ROOM, cx)
            .child(named_words("Two-step PIN", Some(words.into()), cx))
            .children(change)
    }

    /// What happens when Meta keeps messages at the place that is chosen, with the button that
    /// does it.
    fn change_notice(&self, place: &str, cx: &mut Context<Self>) -> Notice {
        let number = &self.number;
        let stops = format!("{number} stops for up to 5 minutes while this changes.");
        let words = match place {
            ONE_HOUR => format!(
                "Meta will delete every message after 1 hour. If it can't deliver a message in \
                 that hour, the message is lost. {stops}"
            ),
            _ => stops,
        };
        let change = Button::new("change-storage", "Change it")
            .working(self.changing.is_some())
            .on_click(cx.listener(|this, _, _, cx| this.change(cx)));
        Notice::new(words).sign(NoticeSign::Clock).button(change)
    }
}

impl PlaceView for PinAndStorage {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) && self.changing.is_none() {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let pin = self.pin.as_ref();
        pin.is_some_and(|pin| pin.update(cx, |pin, cx| pin.close(cx)))
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.changing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }
}

impl Render for PinAndStorage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        let Some(found) = self.found.clone() else {
            return page;
        };
        if self.pin.is_none() {
            let (number, frame) = (self.number.clone(), self.frame.clone());
            self.pin = Some(cx.new(|cx| NewPinWindow::new(number, frame, window, cx)));
        }
        if self.places.is_none() {
            self.make_places(window, cx);
        }
        let places = self.places.as_ref().map(|(places, _)| places.clone());
        let places = div().flex_none().w(px(CHOICE_WIDTH)).children(places);
        let kept = setting_row(ROOM, cx)
            .child(named_words("Where Meta keeps messages", None, cx))
            .child(places);
        let change = self.wanted(cx).map(|place| self.change_notice(&place, cx));
        let refused = self.refused.iter();
        let refused: Vec<Notice> = refused.map(|one| Notice::new(one.why.clone())).collect();
        let notices = change.into_iter().chain(refused);
        let notices = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .mt(px(2.0))
            .children(notices);
        page.child(self.pin(&found, cx)).child(kept).child(notices)
    }
}

//! Making and changing a campaign.

mod about;
pub mod audience;
pub mod chosen;
pub mod columns;
mod moment;
pub mod people_words;
pub mod value_field;
pub mod values;
mod when;
pub mod written;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Number, Part, WhatsAppNews},
};
use gpui::{App, Context, IntoElement, Render, Subscription, Task, Window, div, prelude::*};

use self::{
    about::AboutFields,
    when::{GoesOut, WhenFields},
    written::Written,
};
use crate::whatsapp::{
    CampaignStart, Frame, PlaceView,
    parts::{ask, form_page, phone, phone_side},
    template_form::beside::business_name,
};

/// The form of a campaign.
///
/// Every change goes into `written` first. What the fields, the phone and the buttons show
/// follows from it.
pub struct CampaignForm {
    frame: Frame,
    written: Written,
    goes_out: GoesOut,
    /// The name customers see, over the message on the phone.
    business: String,
    account_read: Option<Task<()>>,
    /// The fields need a window, so they are made when they are first drawn.
    about: Option<AboutFields>,
    when: Option<WhenFields>,
    _heard: Vec<Subscription>,
}

impl CampaignForm {
    pub fn new(_start: CampaignStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let mut heard = Vec::new();
        // The numbers.
        heard.extend(store.map(|store| cx.observe(&store, |_, _, cx| cx.notify())));
        let written = Written {
            from: first_number(&frame, cx),
            ..Written::default()
        };
        let mut this = Self {
            frame,
            written,
            goes_out: GoesOut::default(),
            business: String::new(),
            account_read: None,
            about: None,
            when: None,
            _heard: heard,
        };
        this.read_business(cx);
        this
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        let asked =
            ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, account, cx| {
                if let Some(account) = account {
                    this.business = business_name(&account);
                    cx.notify();
                }
            });
        self.account_read = asked;
    }

    /// Somebody changed the campaign: shows it.
    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }
}

/// The numbers of the business.
fn numbers<'a>(frame: &Frame, cx: &'a App) -> &'a [Number] {
    let store = frame.store().map(|store| store.read(cx));
    let standing = store.and_then(|store| store.whatsapp());
    standing.map_or(&[], |standing| standing.numbers.as_slice())
}

/// The name of the number a campaign goes out from until somebody chooses another.
fn first_number(frame: &Frame, cx: &App) -> String {
    let first = numbers(frame, cx).first();
    first.map_or_else(String::new, |number| number.name.clone())
}

impl PlaceView for CampaignForm {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) {
            self.read_business(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let day = self.when.as_ref().map(|when| when.moment.day.clone());
        if let Some(day) = day.filter(|day| day.read(cx).is_open()) {
            day.update(cx, |day, cx| day.close(cx));
            return true;
        }
        false
    }
}

impl Render for CampaignForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.written.from.is_empty() {
            // The numbers came after the form was opened.
            self.written.from = first_number(&self.frame, cx);
        }
        let about = self.about(window, cx);
        let when = self.when(window, cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(form_page().child(about).child(when))
            .child(phone_side(
                phone("campaign-phone", self.business.clone()),
                cx,
            ))
    }
}
